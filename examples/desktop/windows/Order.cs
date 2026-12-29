// An app made with WPF, which draws all of its controls itself.
using System;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;

static class Program {
    static readonly System.Text.StringBuilder said = new System.Text.StringBuilder();
    static void Say(string what) {
        var at = (long)(DateTime.UtcNow - new DateTime(1970, 1, 1)).TotalMilliseconds;
        lock (said) said.Append(at).Append(" app ").Append(what).Append('\n');
    }
    static void Trace(Window window, TextBox field) {
        var to = Environment.GetEnvironmentVariable("ORDER_LOG");
        if (to == null) return;
        var writer = new System.Threading.Thread(() => {
            for (;;) {
                System.Threading.Thread.Sleep(100);
                string text;
                lock (said) { text = said.ToString(); said.Clear(); }
                if (text != "") System.IO.File.AppendAllText(to, text);
            }
        });
        writer.IsBackground = true;
        writer.Start();
        System.Windows.Interop.ComponentDispatcher.ThreadFilterMessage += (ref System.Windows.Interop.MSG m, ref bool handled) => {
            if (m.message == 0x100 || m.message == 0x101 || m.message == 0x102 || m.message == 0x128)
                Say("message " + m.message.ToString("x") + " key " + m.wParam + " focus " + System.Windows.Input.Keyboard.FocusedElement + " active " + window.IsActive);
        };
        field.PreviewKeyDown += (o, e) => Say("keydown " + e.Key);
        field.PreviewTextInput += (o, e) => Say("textinput '" + e.Text + "'");
        field.TextChanged += (o, e) => Say("text '" + field.Text + "'");
        field.GotKeyboardFocus += (o, e) => Say("field has the focus");
        field.LostKeyboardFocus += (o, e) => Say("field lost the focus to " + e.NewFocus);
        window.Activated += (o, e) => Say("activated");
        window.Deactivated += (o, e) => Say("deactivated");
        window.ContentRendered += (o, e) => Say("rendered");
        var last = DateTime.UtcNow;
        var beat = new System.Windows.Threading.DispatcherTimer(System.Windows.Threading.DispatcherPriority.Background);
        beat.Interval = TimeSpan.FromMilliseconds(100);
        beat.Tick += (o, e) => {
            var gap = (DateTime.UtcNow - last).TotalMilliseconds;
            last = DateTime.UtcNow;
            if (gap > 400) Say("nothing in the background for " + (int)gap + " ms");
        };
        beat.Start();
        Say("starts");
    }
    [STAThread]
    static void Main() {
        var status = new TextBlock { Text = "Nothing ordered" };
        AutomationProperties.SetAutomationId(status, "status");
        var customer = new TextBox();
        AutomationProperties.SetName(customer, "Customer");
        var express = new CheckBox { Content = "Express" };
        var wood = new ComboBox { SelectedIndex = 0 };
        foreach (var name in new[] { "Oak", "Pine", "Ash" }) wood.Items.Add(name);
        AutomationProperties.SetName(wood, "Wood");
        var amount = new Slider { Minimum = 1, Maximum = 10, Value = 1, IsSnapToTickEnabled = true };
        AutomationProperties.SetName(amount, "Amount");
        var parts = new ListBox { Height = 90 };
        for (var part = 1; part <= 100; part++) parts.Items.Add("Part " + part);
        var order = new Button { Content = "Order" };
        order.Click += delegate {
            status.Text = (express.IsChecked == true ? "Express: " : "") + amount.Value + " " + wood.SelectedItem + " for " + customer.Text;
        };
        var ask = new Button { Content = "Cancel" };
        ask.Click += delegate {
            if (MessageBox.Show("Really?", "Cancel", MessageBoxButton.YesNo) == MessageBoxResult.Yes) status.Text = "Cancelled";
        };
        var all = new StackPanel { Margin = new Thickness(12) };
        foreach (UIElement control in new UIElement[] { customer, express, wood, amount, order, ask, status, parts }) all.Children.Add(control);
        var window = new Window { Title = "Order", Width = 360, Height = 380, Content = all };
        Trace(window, customer);
        new Application().Run(window);
    }
}
