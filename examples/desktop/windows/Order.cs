// An app made with WPF, which draws all of its controls itself.
using System;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;

static class Program {
    [STAThread]
    static void Main() {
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
        var all = new StackPanel { Margin = new Thickness(12) };
        foreach (UIElement control in new UIElement[] { customer, express, wood, amount, order, ask, status, parts }) all.Children.Add(control);
        new Application().Run(new Window { Title = "Order", Width = 360, Height = 380, Content = all });
    }
}
