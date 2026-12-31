using System.Runtime.InteropServices;
using System.Text.Json;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Windows.System;

namespace RustyPreview;

public sealed partial class MainWindow
{
    private readonly ComboBox modifiers = new() { Header = "Modifiers", MinWidth = 176 };
    private readonly ComboBox letter = new() { Header = "Letter", MinWidth = 82 };
    private readonly CheckBox readyOnly = new() { Content = "Ready only" };
    private readonly TextBox query = new()
    {
        PlaceholderText = "Search a command, path or shortcut", MaxLength = 180, IsSpellCheckEnabled = false, IsTextPredictionEnabled = false
    };
    private readonly TextBlock shortcutState = Caption("Shortcut off");
    private readonly TextBlock settingsStatus = Caption("Loading shortcut preferences…");
    private readonly TextBlock count = Caption("");
    private readonly TextBlock expiry = Caption("");
    private readonly StackPanel commandDetail = new() { Spacing = 10 };
    private readonly StackPanel welcome = new() { Spacing = 14 };
    private readonly Grid commandBody = new() { RowSpacing = 12 };
    private readonly ListView commands = new();
    private readonly DispatcherTimer hotkeyEvents = new() { Interval = TimeSpan.FromMilliseconds(320) };
    private readonly DispatcherTimer searchDelay = new() { Interval = TimeSpan.FromMilliseconds(120) };
    private Button? apply, toggle;
    private JsonElement[] chords = [];
    private ulong? snapshot;
    private string shortcut = "Ctrl+Alt+J", appName = "", lastQuery = "";
    private int page, searchVersion;
    private uint pid;
    private bool enabled, polling, registering, sending, filling;

    [DllImport("user32.dll")]
    private static extern bool AllowSetForegroundWindow(uint processId);

    private static StackPanel Toolbar(params FrameworkElement[] children)
    {
        var panel = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8 };
        foreach (var child in children) panel.Children.Add(child);
        return panel;
    }

    private static TextBlock Message(string text) => new() { Text = text, TextWrapping = TextWrapping.Wrap };

    private void BuildPages()
    {
        AutomationProperties.SetName(commands, "Commands in the selected window");
        AutomationProperties.SetName(query, "Search this menu");
        shortcutState.VerticalAlignment = count.VerticalAlignment = VerticalAlignment.Center;
        toggle = ActionButton("Shortcut settings", () =>
        {
            if (enabled) return DisableAsync();
            GoTo(1);
            return Task.CompletedTask;
        });
        var actions = Toolbar(expiry, shortcutState, toggle);
        var previous = IconButton("\uE76B", "Previous 100 commands");
        var next = IconButton("\uE76C", "Next 100 commands");
        previous.Click += async (_, _) => await GuardAsync(() => SearchAsync(Math.Max(0, page - 1)));
        next.Click += async (_, _) => await GuardAsync(() => SearchAsync(page + 1));
        var filters = new StackPanel
        {
            Spacing = 10, Children = {
                Row(new FontIcon { Glyph = "\uE721", FontSize = 17 }, query, readyOnly),
                Row(Toolbar(previous, next), count, Toolbar(ActionButton("Refresh", RefreshAsync),
                    ActionButton("Return to app", () => ActAsync(false)), ActionButton("Clear", ClearAsync)))
            }
        };
        commandBody.RowDefinitions.Add(new() { Height = GridLength.Auto });
        commandBody.RowDefinitions.Add(new());
        commandBody.RowDefinitions.Add(new() { Height = GridLength.Auto });
        commandBody.Children.Add(filters);
        Grid.SetRow(commands, 1);
        commandBody.Children.Add(commands);
        var selected = Card(new ScrollViewer { MaxHeight = 140, Content = commandDetail });
        Grid.SetRow(selected, 2);
        commandBody.Children.Add(selected);
        var picker = new Grid();
        picker.Children.Add(new ScrollViewer { Content = welcome });
        picker.Children.Add(commandBody);
        AddPage("Commands", "\uE721", picker, LoadSettingsAsync, actions);

        letter.ItemsSource = Enumerable.Range('A', 26).Select(key => ((char)key).ToString()).ToArray();
        apply = ActionButton("Enable shortcut", EnableAsync, true);
        var settings = new StackPanel
        {
            Spacing = 14, Children = {
                Card(new StackPanel { Spacing = 12, Children = {
                    Heading("Choose a shortcut"), settingsStatus, Toolbar(modifiers, letter),
                    Toolbar(apply, ActionButton("Turn off", DisableAsync)),
                    Message("Enabling registers one global shortcut for this session. Focus a trusted desktop app and press it to read the attached Win32 menu. If a replacement conflicts, your current shortcut stays registered.")
                }}),
                Card(new StackPanel { Spacing = 10, Children = {
                    Heading("What stays private"),
                    Message("There is no desktop scan, keyboard hook, screenshot or clipboard access. Only the chord and Ready-only filter are saved. The current menu stays in memory for up to three minutes. Turn off or close Invoke to release the shortcut."),
                    Message("Only ordinary navigation and view commands with known paths can run. Unsupported or ambiguous entries are browse-only. System and elevated windows are excluded. Use only trusted apps: the app controls its menu labels and actions.")
                }})
            }
        };
        AddPage("Shortcut", "\uE765", new ScrollViewer { Content = settings }, LoadSettingsAsync);
        ClearView("Choose a shortcut to begin.");
        query.TextChanged += (_, _) =>
        {
            if (snapshot == null || filling) return;
            searchVersion++;
            commands.SelectedIndex = -1;
            searchDelay.Stop();
            searchDelay.Start();
        };
        searchDelay.Tick += async (_, _) =>
        {
            searchDelay.Stop();
            await GuardAsync(() => SearchAsync(0));
        };
        readyOnly.Click += async (_, _) => await GuardAsync(async () =>
        {
            bool ready = readyOnly.IsChecked == true;
            try { await CallAsync(new { op = "filter", ready }); }
            catch (PreviewException) { readyOnly.IsChecked = !ready; throw; }
            await SearchAsync(0);
        });
        commands.SelectionChanged += (_, _) => { if (!filling) ShowCommand(); };
        commands.KeyDown += async (_, args) =>
        {
            if (args.Key != VirtualKey.Enter || args.KeyStatus.WasKeyDown) return;
            args.Handled = true;
            await GuardAsync(() => ActAsync(true));
        };
        query.KeyDown += async (_, args) =>
        {
            if (args.Key is VirtualKey.Up or VirtualKey.Down or VirtualKey.PageUp or VirtualKey.PageDown)
            {
                args.Handled = true;
                int delta = args.Key switch { VirtualKey.Up => -1, VirtualKey.Down => 1, VirtualKey.PageUp => -7, _ => 7 };
                if (commands.Items.Count == 0 || query.Text != lastQuery) return;
                await GuardAsync(() => MoveSelectionAsync(delta));
            }
            else if (args.Key == VirtualKey.Enter && !args.KeyStatus.WasKeyDown)
            {
                args.Handled = true;
                await GuardAsync(() => ActAsync(true));
            }
        };
        hotkeyEvents.Tick += async (_, _) =>
        {
            if (polling || registering || sending || !enabled) return;
            polling = true;
            try { await GuardAsync(PollAsync); }
            finally { polling = false; }
        };
        AddAccelerator(VirtualKey.F, VirtualKeyModifiers.Control, () =>
        {
            if (snapshot == null) return;
            GoTo(0);
            query.Focus(FocusState.Keyboard);
        });
        AddAccelerator(VirtualKey.F5, VirtualKeyModifiers.None, async () =>
        {
            if (hostIndex == 0) await GuardAsync(RefreshAsync);
        });
        AddAccelerator(VirtualKey.Escape, VirtualKeyModifiers.None, async () =>
        {
            if (hostIndex != 0 || snapshot == null) return;
            if (query.Text.Length != 0) query.Text = "";
            else await GuardAsync(() => ActAsync(false));
        });
        CanClosePreviewAsync = () => Task.FromResult(!sending && !registering);
    }

    private async Task MoveSelectionAsync(int delta)
    {
        int index = commands.SelectedIndex + delta;
        if (index < 0 && page > 0 || index >= commands.Items.Count && page * 100 + commands.Items.Count < matchTotal)
        {
            int nextPage = page + Math.Sign(delta);
            index -= Math.Sign(delta) * 100;
            await SearchAsync(nextPage);
            if (page != nextPage || commands.Items.Count == 0 || lastQuery != query.Text) return;
        }
        commands.SelectedIndex = Math.Clamp(index, 0, commands.Items.Count - 1);
        commands.ScrollIntoView(commands.SelectedItem);
    }

    private int matchTotal;

    private async Task LoadSettingsAsync()
    {
        if (chords.Length == 0) Settings(await CallAsync(new { op = "settings" }));
    }

    private void Settings(JsonElement settings)
    {
        enabled = settings.GetProperty("enabled").GetBoolean();
        shortcut = settings.GetProperty("label").ToString();
        chords = settings.GetProperty("choices").EnumerateArray().ToArray();
        modifiers.ItemsSource = chords.Select(c => c.GetProperty("label").ToString()).ToArray();
        modifiers.SelectedIndex = Array.FindIndex(chords, value =>
            value.GetProperty("mask").GetUInt32() == settings.GetProperty("modifiers").GetUInt32());
        letter.SelectedItem = settings.GetProperty("letter").ToString();
        readyOnly.IsChecked = settings.GetProperty("ready").GetBoolean();
        shortcutState.Text = settingsStatus.Text = enabled ? $"On  ·  {shortcut}" : $"Off  ·  {shortcut}";
        if (apply != null) apply.Content = enabled ? "Replace shortcut" : "Enable shortcut";
        if (toggle != null) toggle.Content = enabled ? "Turn off" : "Shortcut settings";
        if (enabled) hotkeyEvents.Start();
        else hotkeyEvents.Stop();
    }

    private async Task EnableAsync()
    {
        if (registering || sending || modifiers.SelectedIndex < 0 || letter.SelectedItem is not string selected) return;
        registering = true;
        try
        {
            uint mask = chords[modifiers.SelectedIndex].GetProperty("mask").GetUInt32();
            string old = shortcut;
            string chord = $"{chords[modifiers.SelectedIndex].GetProperty("label")}+{selected}";
            if (!await ConfirmAsync($"{(enabled ? "Replace shortcut with" : "Enable")} {chord}?",
                "Register this global shortcut until you turn it off or close Invoke. Each press in another app reads its attached menu. Labels may include personal details. No command runs without a second review." +
                (chord == "Ctrl+Alt+J" ? "\n\nThis also reserves the Worksets shortcut; open Worksets from the sidebar instead." : ""), "Enable once")) return;
            Settings(await CallAsync(new { op = "enable", owner = Hwnd.ToInt64(), modifiers = mask, letter = selected, requested = true, confirmed = true }));
            if (old != shortcut || snapshot == null) ClearView($"Focus a trusted app, then press {shortcut}.");
            GoTo(0);
            Notify($"{shortcut} enabled for this session.", InfoBarSeverity.Success);
        }
        finally { registering = false; }
    }

    private async Task DisableAsync()
    {
        if (registering || sending) return;
        registering = true;
        try
        {
            hotkeyEvents.Stop();
            ClearView("Shortcut off. No menu is held.");
            Settings(await CallAsync(new { op = "disable" }));
            ClearView("Shortcut off. No menu is held.");
        }
        finally { registering = false; }
    }

    private void ClearView(string title)
    {
        searchDelay.Stop();
        searchVersion++;
        snapshot = null;
        filling = true;
        commands.Items.Clear();
        commandDetail.Children.Clear();
        query.Text = lastQuery = appName = count.Text = expiry.Text = "";
        filling = false;
        commandBody.Visibility = Visibility.Collapsed;
        welcome.Visibility = Visibility.Visible;
        welcome.Children.Clear();
        var intro = new StackPanel { Spacing = 12 };
        var heading = Heading(title);
        heading.TextWrapping = TextWrapping.Wrap;
        intro.Children.Add(heading);
        intro.Children.Add(Message(enabled
            ? $"With Invoke open or minimized, press {shortcut} in a desktop app. This replaces the last snapshot."
            : "Enable a shortcut, then press it in another application. No menu is read before you press it."));
        intro.Children.Add(ActionButton("Shortcut and privacy", () => { GoTo(1); return Task.CompletedTask; }, !enabled));
        welcome.Children.Add(Card(intro));
        welcome.Children.Add(Card(new StackPanel { Spacing = 10, Children = {
            Heading("Browse before acting"),
            Message("Search by path, command or shortcut. Selecting a row never runs it. Enter or Invoke lets you confirm a Ready command. Esc clears search, then returns to the app without sending a command."),
            Message("Only text menus attached to desktop windows are supported. Ribbons, custom toolbars, web views and protected windows may not expose any commands.")
        }}));
    }

    private async Task ClearAsync()
    {
        ClearView("Menu cleared.");
        await CallAsync(new { op = "clear" });
    }

    private async Task PollAsync()
    {
        try
        {
            var update = await CallAsync(new { op = "poll" });
            if (registering || !enabled) return;
            switch (update.GetProperty("event").ToString())
            {
                case "none":
                    if (snapshot != null && update.GetProperty("remaining") is { ValueKind: JsonValueKind.Number } seconds)
                        expiry.Text = $"Expires in {TimeSpan.FromSeconds(seconds.GetInt32()):mm\\:ss}";
                    break;
                case "off":
                    Settings(await CallAsync(new { op = "settings" }));
                    ClearView("Shortcut stopped. Enable it again to continue.");
                    break;
                case "expired":
                    ClearView("Menu expired. Press the shortcut again.");
                    break;
                case "snapshot":
                    ClearView("Preparing the new menu…");
                    snapshot = update.GetProperty("generation").GetUInt64();
                    GoTo(0);
                    await SearchAsync(0);
                    if (snapshot != null && !hostDialog)
                    {
                        Activate();
                        query.Focus(FocusState.Keyboard);
                    }
                    break;
            }
        }
        catch (PreviewException ex)
        {
            ClearView("This menu is unavailable.");
            if (ex.Disconnected)
            {
                hotkeyEvents.Stop();
                enabled = false;
                chords = [];
            }
            throw;
        }
    }

    private Task RefreshAsync() => SearchAsync(0, true);

    private async Task SearchAsync(int requestedPage, bool refresh = false)
    {
        if (snapshot is not ulong generation || sending) return;
        int request = ++searchVersion;
        string text = query.Text;
        if (refresh) count.Text = "Rechecking the menu…";
        JsonElement result;
        try { result = await CallAsync(new { op = refresh ? "refresh" : "search", generation, query = text, page = requestedPage }); }
        catch (PreviewException)
        {
            if (request == searchVersion) ClearView("Menu changed. Press the shortcut again.");
            throw;
        }
        if (request != searchVersion || generation != snapshot || !enabled) return;
        snapshot = result.GetProperty("generation").GetUInt64();
        pid = result.GetProperty("pid").GetUInt32();
        appName = result.GetProperty("app").ToString();
        page = result.GetProperty("page").GetInt32();
        int total = result.GetProperty("total").GetInt32(), matches = result.GetProperty("matches").GetInt32();
        matchTotal = matches;
        lastQuery = text;
        filling = true;
        try
        {
            commands.Items.Clear();
            foreach (var command in result.GetProperty("items").EnumerateArray())
            {
                string path = command.GetProperty("path").ToString();
                string status = command.GetProperty("status").ToString();
                string accelerator = command.GetProperty("shortcut").ToString();
                bool check = command.GetProperty("checked").GetBoolean();
                var line = new StackPanel { Margin = new Thickness(0, 7, 0, 7), Spacing = 3 };
                line.Children.Add(Label(path));
                if (accelerator.Length > 0) line.Children.Add(Caption(accelerator));
                var row = new ListViewItem
                {
                    Tag = command, HorizontalContentAlignment = HorizontalAlignment.Stretch,
                    Content = Row(new FontIcon { Glyph = check ? "\uE73E" : "\uE8A1", FontSize = 16 }, line, Caption(status))
                };
                AutomationProperties.SetName(row, $"{(check ? "Checked, " : "")}{path}, {accelerator}, {status}");
                commands.Items.Add(row);
            }
            if (commands.Items.Count != 0) commands.SelectedIndex = 0;
        }
        finally { filling = false; }
        string range = matches > 100 ? $" {page * 100 + 1}–{page * 100 + commands.Items.Count} of" : "";
        count.Text = $"{appName}  · {range} {matches} / {total}";
        welcome.Visibility = Visibility.Collapsed;
        commandBody.Visibility = Visibility.Visible;
        ShowCommand();
    }

    private void ShowCommand()
    {
        commandDetail.Children.Clear();
        if (commands.SelectedItem is not ListViewItem { Tag: JsonElement command })
        {
            commandDetail.Children.Add(Message("No matching command. Try another search, turn off Ready only, or choose an app with standard menus."));
            return;
        }
        string path = command.GetProperty("path").ToString();
        bool ready = command.GetProperty("ready").GetBoolean();
        var invoke = ActionButton("Invoke…", () => ActAsync(true), ready);
        invoke.IsEnabled = ready;
        commandDetail.Children.Add(Row(new FontIcon { Glyph = "\uE8A1" }, Message(path), invoke));
        commandDetail.Children.Add(Message(command.GetProperty("detail").ToString()));
    }

    private async Task ActAsync(bool run)
    {
        if (sending || registering || snapshot is not ulong generation) return;
        int? index = null;
        if (run)
        {
            if (lastQuery != query.Text || commands.SelectedItem is not ListViewItem { Tag: JsonElement command } ||
                !command.GetProperty("ready").GetBoolean()) return;
            index = command.GetProperty("index").GetInt32();
            if (!await ConfirmAsync("Invoke this command?", $"{appName}\n{command.GetProperty("path")}\n\nOnly continue if you trust this app. Invoke will switch to it and recheck the command.", "Invoke")
                || generation != snapshot) return;
        }
        sending = true;
        try
        {
            AllowSetForegroundWindow(pid);
            ClearView(run ? "Rechecking the command…" : "Returning to the app…");
            await CallAsync(new { op = run ? "invoke" : "return", generation, index, confirmed = run });
            ClearView(run ? "Command requested. The app controls the result." : "Returned without sending a command.");
        }
        catch (PreviewException) { ClearView("Menu cleared. Check the target before retrying."); throw; }
        finally { sending = false; }
    }

    partial void OnPreviewClosed()
    {
        hotkeyEvents.Stop();
        searchDelay.Stop();
    }
}
