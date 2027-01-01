using System.Runtime.InteropServices;
using System.Text.Json;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Windows.System;

namespace RustyPreview;

public sealed partial class MainWindow
{
    private readonly ComboBox modifiers = new() { Header = "Modifiers", HorizontalAlignment = HorizontalAlignment.Stretch };
    private readonly ComboBox letter = new() { Header = "Letter", HorizontalAlignment = HorizontalAlignment.Stretch };
    private readonly CheckBox readyOnly = new() { Content = "Ready only" };
    private readonly TextBox query = new()
    {
        PlaceholderText = "Search a command, path or shortcut", MaxLength = 180, IsSpellCheckEnabled = false, IsTextPredictionEnabled = false
    };
    private readonly TextBlock shortcutState = Caption("Shortcut off");
    private readonly TextBlock settingsStatus = Hint("Loading shortcut preferences…");
    private readonly TextBlock proposed = Hint("");
    private readonly TextBlock count = Hint("");
    private readonly TextBlock appLabel = Heading("");
    private readonly TextBlock expiry = RustyUi.Cell("", true, true);
    private readonly InfoBar worksetsNotice = new()
    {
        IsClosable = false, Message = "Ctrl+Alt+J is also used by Worksets. While this shortcut is on, open Worksets from the sidebar."
    };
    private readonly StackPanel commandDetail = new() { Spacing = 10 };
    private readonly ScrollViewer detailView = new();
    private readonly ScrollViewer welcome = new(), commandBody = new();
    private readonly Border results = new();
    private Grid? commandSplit;
    private readonly ListView commands = new();
    private readonly Button previous = IconButton("\uE76B", "Previous 100 commands");
    private readonly Button next = IconButton("\uE76C", "Next 100 commands");
    private readonly DispatcherTimer hotkeyEvents = new() { Interval = TimeSpan.FromMilliseconds(320) };
    private readonly DispatcherTimer searchDelay = new() { Interval = TimeSpan.FromMilliseconds(120) };
    private Button? apply, toggle, turnOff;
    private JsonElement[] chords = [];
    private ulong? snapshot;
    private string shortcut = "Ctrl+Alt+J", appName = "", lastQuery = "";
    private int page, searchVersion;
    private uint pid;
    private bool enabled, polling, registering, sending, filling;

    [DllImport("user32.dll")]
    private static extern bool AllowSetForegroundWindow(uint processId);

    private static TextBlock Hint(string text)
    {
        var hint = Caption(text);
        hint.TextWrapping = TextWrapping.Wrap;
        return hint;
    }

    private static TextBlock Message(string text) => new() { Text = text, TextWrapping = TextWrapping.Wrap };

    private static Grid CommandColumns(FrameworkElement title, FrameworkElement accelerator, FrameworkElement status) =>
        RustyUi.Cells((title, 2.45), (accelerator, 1.15), (status, 1.05));

    private void BuildCommandSearch()
    {
        AutomationProperties.SetName(commands, "Commands in the selected window");
        AutomationProperties.SetName(query, "Search this menu");
        ToolTipService.SetToolTip(query, "Search by command, menu path or shortcut (Ctrl+F)");
        ToolTipService.SetToolTip(readyOnly, "Show only commands eligible for confirmation");
        appLabel.TextWrapping = TextWrapping.Wrap;
        count.VerticalAlignment = VerticalAlignment.Center;
        previous.Click += async (_, _) => await GuardAsync(() => SearchAsync(Math.Max(0, page - 1)));
        next.Click += async (_, _) => await GuardAsync(() => SearchAsync(page + 1));
        var refresh = ActionButton("Refresh", RefreshAsync);
        var back = ActionButton("Return to app", () => ActAsync(false));
        var clear = ActionButton("Clear", ClearAsync);
        ToolTipService.SetToolTip(refresh, "Recheck this app’s menu (F5)");
        ToolTipService.SetToolTip(back, "Return without requesting a command");
        ToolTipService.SetToolTip(clear, "Forget this menu without changing windows");
        var controls = RustyUi.Toolbar(refresh, back, clear);
        controls.HorizontalAlignment = HorizontalAlignment.Right;
        var menu = Row(new FontIcon { Glyph = "\uECAA", FontSize = 17 }, appLabel, expiry);
        var filters = new StackPanel
        {
            Spacing = 8, Children = {
                RustyUi.Pair(menu, controls, 625, 1.12),
                Row(new FontIcon { Glyph = "\uE721", FontSize = 17 }, query, readyOnly),
                Row(new Grid(), count, RustyUi.Toolbar(previous, next))
            }
        };
        var header = RustyUi.Inset(CommandColumns(RustyUi.Cell("Command and menu", muted: true),
            RustyUi.Cell("Shortcut", muted: true), RustyUi.Cell("Availability", muted: true)));
        header.Padding = new Thickness(12, 8, 14, 8);
        commands.Header = header;
        var list = Card(commands);
        list.Padding = new Thickness(5);
        detailView.Content = commandDetail;
        var selected = Card(detailView);
        selected.VerticalAlignment = VerticalAlignment.Top;
        const double breakpoint = 835;
        commandSplit = RustyUi.Pair(list, selected, breakpoint, 1.8);
        commandBody.Content = new StackPanel { Spacing = 10, Children = { filters, results } };
        void Fit()
        {
            bool wide = commandBody.ActualWidth >= breakpoint;
            double room = Math.Max(220, commandBody.ActualHeight - filters.ActualHeight - 10);
            list.Height = wide ? room : Math.Clamp(room - 160, 185, room);
            selected.MaxHeight = wide ? room : double.PositiveInfinity;
        }
        commandBody.SizeChanged += (_, _) => Fit();
        filters.SizeChanged += (_, _) => Fit();
        Fit();
    }

    private ScrollViewer ShortcutPage()
    {
        letter.ItemsSource = Enumerable.Range('A', 26).Select(key => ((char)key).ToString()).ToArray();
        apply = ActionButton("Enable shortcut", EnableAsync, true);
        turnOff = ActionButton("Turn off", DisableAsync);
        modifiers.SelectionChanged += (_, _) => UpdateProposedShortcut();
        letter.SelectionChanged += (_, _) => UpdateProposedShortcut();
        var settings = Card(new StackPanel
        {
            Spacing = 10, Children = {
                Heading("Session shortcut"), settingsStatus,
                RustyUi.Pair(modifiers, letter, 275, 2.1), proposed, worksetsNotice,
                RustyUi.Toolbar(apply, turnOff),
                Hint("A global shortcut is registered only for this session. If a replacement conflicts, your current shortcut stays registered.")
            }
        });
        var privacy = Card(new StackPanel
        {
            Spacing = 10, Children = {
                Heading("Menu privacy"),
                Message("Press the shortcut in a trusted desktop app to read its attached Win32 menu. There is no desktop scan, keyboard hook, screenshot or clipboard access."),
                Message("Only the shortcut and Ready only filter are saved. The current menu stays in memory for up to three minutes. Turn off the shortcut or close Invoke to release it and clear the menu."),
                RustyUi.Inset(Hint("Only known navigation and view commands can run. Unsupported or ambiguous entries are browse-only. System and elevated windows are excluded. The app controls its menu labels and actions."))
            }
        });
        return new ScrollViewer { Content = RustyUi.Pair(settings, privacy, 690) };
    }

    private void UpdateProposedShortcut()
    {
        string chord = modifiers.SelectedItem is string keys && letter.SelectedItem is string key ? $"{keys}+{key}" : "";
        proposed.Visibility = ShowIf(chord.Length > 0 && chord != shortcut);
        proposed.Text = $"New shortcut: {chord}";
        worksetsNotice.IsOpen = chord == "Ctrl+Alt+J";
    }

    private void BuildPages()
    {
        BuildCommandSearch();
        shortcutState.Margin = new Thickness(0, 8, 4, 0);
        toggle = ActionButton("Shortcut settings", () =>
        {
            if (enabled) return DisableAsync();
            GoTo(1);
            return Task.CompletedTask;
        });
        var picker = new Grid { Children = { welcome, commandBody } };
        AddPage("Commands", "\uE721", picker, LoadSettingsAsync, RustyUi.Toolbar(shortcutState, toggle));
        AddPage("Shortcut", "\uE765", ShortcutPage(), LoadSettingsAsync);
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
        UpdateShortcutState();
        if (enabled) hotkeyEvents.Start();
        else hotkeyEvents.Stop();
    }

    private void UpdateShortcutState()
    {
        shortcutState.Text = enabled ? $"On  ·  {shortcut}" : $"Off  ·  {shortcut}";
        settingsStatus.Text = enabled ? $"Registered: {shortcut}" : $"Off  ·  Saved shortcut: {shortcut}";
        if (apply != null) apply.Content = enabled ? "Replace shortcut" : "Enable shortcut";
        if (toggle != null) toggle.Content = enabled ? "Turn off" : "Shortcut settings";
        if (turnOff != null) turnOff.Visibility = ShowIf(enabled);
        UpdateProposedShortcut();
    }

    private async Task EnableAsync()
    {
        if (registering || sending || modifiers.SelectedIndex < 0 || modifiers.SelectedIndex >= chords.Length ||
            letter.SelectedItem is not string selected) return;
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
            if (old != shortcut || snapshot == null) ClearView("Ready to read a menu");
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

    private static Border KeyGuide()
    {
        static Grid Gesture(string keys, string action) =>
            RustyUi.Cells((RustyUi.Cell(keys, muted: true), 1), (Message(action), 2.35));
        return Card(new StackPanel
        {
            Spacing = 10, Children = {
                Heading("Browse a menu"),
                Gesture("Ctrl+F", "Search by path, command or shortcut."),
                Gesture("↑ / ↓", "Move the selection without running it."),
                Gesture("Enter", "Review a Ready command."),
                Gesture("F5", "Refresh the current menu."),
                Gesture("Esc", "Clear search, then return to the app without sending a command.")
            }
        });
    }

    private void ClearView(string title)
    {
        searchDelay.Stop();
        searchVersion++;
        snapshot = null;
        filling = true;
        commands.Items.Clear();
        commandDetail.Children.Clear();
        results.Child = null;
        query.Text = lastQuery = appLabel.Text = appName = count.Text = expiry.Text = "";
        filling = false;
        commandBody.Visibility = Visibility.Collapsed;
        welcome.Visibility = Visibility.Visible;
        var state = RustyUi.Empty(enabled ? "\uE721" : "\uE765", title, enabled
            ? $"Focus a trusted desktop app and press {shortcut} with Invoke open or minimized. Each press replaces the last menu."
            : "Choose a key combination and enable it for this session. No menu is read until you press it in another app.");
        var support = Card(new StackPanel
        {
            Spacing = 10, Children = {
                Heading("Supported windows"),
                Message("Invoke reads text menus attached to desktop windows. Ribbons, custom toolbars, web views and protected windows may expose no commands."),
                Hint("Use the app’s main window. A check mark means the app marked an item as checked, not that it can run."),
                ActionButton("Shortcut and privacy", () => { GoTo(1); return Task.CompletedTask; }, !enabled)
            }
        });
        welcome.Content = new StackPanel { Spacing = 12, Children = { state, RustyUi.Pair(KeyGuide(), support, 665) } };
        if (welcome.VerticalOffset > 0) welcome.ChangeView(null, 0, null, true);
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
            if (ex.Disconnected)
            {
                hotkeyEvents.Stop();
                enabled = false;
                chords = [];
                UpdateShortcutState();
            }
            ClearView("This menu is unavailable.");
            throw;
        }
    }

    private Task RefreshAsync() => SearchAsync(0, true);

    private static ListViewItem CommandRow(JsonElement command)
    {
        string path = command.GetProperty("path").ToString();
        string name = command.GetProperty("name").ToString();
        string status = command.GetProperty("status").ToString();
        string accelerator = command.GetProperty("shortcut").ToString();
        bool check = command.GetProperty("checked").GetBoolean();
        bool ready = command.GetProperty("ready").GetBoolean();
        var title = RustyUi.Cell(name);
        title.FontWeight = Microsoft.UI.Text.FontWeights.SemiBold;
        var labels = new StackPanel { Spacing = 2, Children = { title } };
        string suffix = $"  ›  {name}";
        if (path != name) labels.Children.Add(RustyUi.Cell(
            path.EndsWith(suffix, StringComparison.Ordinal) ? path[..^suffix.Length] : path, muted: true));
        var commandName = new Grid { ColumnSpacing = 8 };
        commandName.ColumnDefinitions.Add(new() { Width = GridLength.Auto });
        commandName.ColumnDefinitions.Add(new());
        commandName.Children.Add(new FontIcon { Glyph = check ? "\uE73E" : "\uE8A1", FontSize = 14, Width = 16 });
        Grid.SetColumn(labels, 1);
        commandName.Children.Add(labels);
        var key = RustyUi.Cell(accelerator.Length == 0 ? "—" : accelerator, muted: true);
        var state = RustyUi.Cell(status, muted: !ready);
        if (ready) state.FontWeight = Microsoft.UI.Text.FontWeights.SemiBold;
        var row = new ListViewItem
        {
            Tag = command, Style = StyleFor("ResultItem"), Content = CommandColumns(commandName, key, state)
        };
        AutomationProperties.SetName(row, $"{(check ? "Checked, " : "")}{path}, {accelerator}, {status}");
        return row;
    }

    private FrameworkElement EmptyResults(int total)
    {
        if (total == 0) return RustyUi.Empty("\uE8A1", "No text commands",
            "Try the app’s main window after it finishes loading. Custom menus and ribbons may not expose any commands.");
        bool search = !string.IsNullOrWhiteSpace(query.Text);
        var state = new StackPanel { Spacing = 10 };
        state.Children.Add(RustyUi.Empty("\uE721", search ? "No matching commands" : "No Ready commands",
            readyOnly.IsChecked == true
                ? "Turn off Ready only to browse other entries. Browse-only commands still can’t run."
                : "Try a shorter name, another part of the menu path or a shortcut."));
        if (search) state.Children.Add(ActionButton("Clear search", () =>
        {
            query.Text = "";
            query.Focus(FocusState.Keyboard);
            return Task.CompletedTask;
        }));
        return state;
    }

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
            foreach (var command in result.GetProperty("items").EnumerateArray()) commands.Items.Add(CommandRow(command));
            if (commands.Items.Count != 0)
            {
                if (results.Child != commandSplit) results.Child = commandSplit;
                commands.SelectedIndex = 0;
                commands.ScrollIntoView(commands.SelectedItem);
            }
            else results.Child = EmptyResults(total);
        }
        finally { filling = false; }
        previous.IsEnabled = page > 0;
        next.IsEnabled = page * 100 + commands.Items.Count < matches;
        previous.Visibility = next.Visibility = ShowIf(matches > 100);
        appLabel.Text = appName;
        string range = matches > 100 ? $"{page * 100 + 1:N0}–{page * 100 + commands.Items.Count:N0} of " : "";
        count.Text = $"{range}{matches:N0} {(matches == 1 ? "match" : "matches")}  ·  {total:N0} commands in this menu";
        welcome.Visibility = Visibility.Collapsed;
        commandBody.Visibility = Visibility.Visible;
        if (commandBody.VerticalOffset > 0) commandBody.ChangeView(null, 0, null, true);
        ShowCommand();
    }

    private void ShowCommand()
    {
        commandDetail.Children.Clear();
        if (commands.SelectedItem is not ListViewItem { Tag: JsonElement command })
        {
            if (commands.Items.Count > 0)
                commandDetail.Children.Add(Hint(query.Text != lastQuery ? "Searching…" : "Select a command to review its availability."));
            return;
        }
        if (detailView.VerticalOffset > 0) detailView.ChangeView(null, 0, null, true);
        string path = command.GetProperty("path").ToString();
        string accelerator = command.GetProperty("shortcut").ToString();
        bool ready = command.GetProperty("ready").GetBoolean();
        var badges = RustyUi.Toolbar(RustyUi.Badge(command.GetProperty("status").ToString()));
        if (command.GetProperty("checked").GetBoolean()) badges.Children.Add(RustyUi.Badge("Checked"));
        if (accelerator.Length > 0) badges.Children.Add(RustyUi.Badge(accelerator));
        var selected = new StackPanel
        {
            Spacing = 8, Children = { badges, Message(path), Hint(command.GetProperty("detail").ToString()) }
        };
        var invoke = ActionButton("Invoke…", () => ActAsync(true), ready);
        invoke.IsEnabled = ready;
        ToolTipService.SetToolTip(invoke, "Review this command before sending it (Enter)");
        var action = new StackPanel { Spacing = 6, Children = { invoke } };
        if (ready) action.Children.Add(Hint("Enter opens a confirmation."));
        commandDetail.Children.Add(RustyUi.Pair(selected, action, 535, 2.5));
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
