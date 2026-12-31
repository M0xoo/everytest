// An app made with WPF, which draws all of its controls itself.
using System;
using System.Threading;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;

static class Program {
#if NOISY
    [System.Runtime.InteropServices.DllImport("kernel32.dll")] static extern uint GetCurrentThreadId();
    [System.Runtime.InteropServices.DllImport("user32.dll")] static extern bool PostThreadMessage(uint thread, uint message, IntPtr first, IntPtr second);
#endif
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
#if NOISY
        // Trial: messages of no meaning come all the time, as from a mouse that moves.
        var here = GetCurrentThreadId();
        new Thread(() => { while (true) { PostThreadMessage(here, 0, IntPtr.Zero, IntPtr.Zero); Thread.SpinWait(8000); } }) { IsBackground = true }.Start();
#endif
        new Application().Run(new Window { Title = "Order", Width = 360, Height = 410, Content = all });
    }
}
