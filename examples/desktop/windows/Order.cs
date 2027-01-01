// An app made with WPF, which draws all of its controls itself.
using System;
using System.Runtime.InteropServices;
using System.Threading;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Interop;

static class Program {
    [DllImport("kernel32.dll")] static extern uint GetCurrentThreadId();
    [DllImport("user32.dll")] static extern bool PostThreadMessage(uint thread, uint message, IntPtr first, IntPtr second);

    [STAThread]
    static void Main(string[] options) {
        var status = new TextBlock { Text = "Nothing ordered" };
        AutomationProperties.SetAutomationId(status, "status");
        var customer = new TextBox();
        AutomationProperties.SetName(customer, "Customer");
        // as with a binding, what is written counts once something else has the focus
        var name = "";
        customer.LostKeyboardFocus += delegate { name = customer.Text; };
        var express = new CheckBox { Content = "Express" };
        var wood = new ComboBox { SelectedIndex = 0 };
        foreach (var kind in new[] { "Oak", "Pine", "Ash" }) wood.Items.Add(kind);
        AutomationProperties.SetName(wood, "Wood");
        var amount = new Slider { Minimum = 1, Maximum = 10, Value = 1, IsSnapToTickEnabled = true };
        AutomationProperties.SetName(amount, "Amount");
        var parts = new ListBox { Height = 90 };
        for (var part = 1; part <= 100; part++) parts.Items.Add("Part " + part);
        var order = new Button { Content = "Order" };
        order.Click += delegate {
            status.Text = (express.IsChecked == true ? "Express: " : "") + amount.Value + " " + wood.SelectedItem + " for " + name;
        };
        var ask = new Button { Content = "Cancel" };
        ask.Click += delegate {
            if (MessageBox.Show("Really?", "Cancel", MessageBoxButton.YesNo) == MessageBoxResult.Yes) status.Text = "Cancelled";
        };
        var stock = new Button { Content = "Check stock", Focusable = false };
        stock.Click += delegate {
            Thread.Sleep(2500);
            status.Text = "In stock";
        };
        var all = new StackPanel { Margin = new Thickness(12) };
        foreach (UIElement control in new UIElement[] { customer, express, wood, amount, order, ask, stock, status, parts }) all.Children.Add(control);
        parts.SelectionChanged += delegate { Effects.Tell("chose " + parts.SelectedItem); };
        parts.AddHandler(ScrollViewer.ScrollChangedEvent, new ScrollChangedEventHandler(delegate(object sender, ScrollChangedEventArgs e) {
            if (e.VerticalChange != 0) Effects.Tell("place of parts=" + e.VerticalOffset);
        }));
        if (Array.IndexOf(options, "--restless") >= 0) {
            // For a second after the key End, the next message is always there before the last one is done.
            // WPF lets clicks from outside wait until there is none.
            var own = GetCurrentThreadId();
            var clock = new System.Diagnostics.Stopwatch();
            ComponentDispatcher.ThreadFilterMessage += delegate(ref MSG message, ref bool handled) {
                if (message.message == 0 && message.hwnd == IntPtr.Zero && clock.ElapsedMilliseconds < 1000) PostThreadMessage(own, 0, IntPtr.Zero, IntPtr.Zero);
            };
            customer.PreviewKeyDown += delegate(object sender, KeyEventArgs e) {
                if (e.Key != Key.End) return;
                clock.Restart();
                PostThreadMessage(own, 0, IntPtr.Zero, IntPtr.Zero);
            };
        }
        new Application().Run(new Window { Title = "Order", Width = 360, Height = 410, Content = all });
    }
}
