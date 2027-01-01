// The controls that Notes does not have: tabs, a tree, a table, a menu of Windows itself, and something to drag.
using System;
using System.Drawing;
using System.Windows.Forms;

static class Program {
    [STAThread]
    static void Main() {
        Application.EnableVisualStyles();
        Application.Run(new Workbench());
    }
}

sealed class Workbench : Form {
    readonly Label status = new Label { Name = "status", Dock = DockStyle.Bottom, Text = "Ready" };

    public Workbench() {
        Text = "Workbench";
        ClientSize = new Size(460, 380);

        var tree = new TreeView { Name = "folders", Dock = DockStyle.Fill };
        tree.Nodes.Add("Iron").Nodes.Add("Nails");
        tree.AfterSelect += delegate(object sender, TreeViewEventArgs e) { status.Text = "In " + e.Node.Text; };

        var tools = new ListView { Name = "tools", Dock = DockStyle.Fill, View = View.Details, FullRowSelect = true, MultiSelect = false, LabelEdit = true };
        tools.Columns.Add("Name", 150);
        tools.Columns.Add("Weight", 100);
        for (var tool = 1; tool <= 100; tool++) tools.Items.Add(new ListViewItem(new[] { "Tool " + tool, tool + " g" }));
        tools.SelectedIndexChanged += delegate { if (tools.SelectedItems.Count > 0) status.Text = "Chose " + tools.SelectedItems[0].Text; };
        tools.ColumnClick += delegate(object sender, ColumnClickEventArgs e) { status.Text = "Sorted by " + tools.Columns[e.Column].Text; };

        tools.KeyDown += delegate(object sender, KeyEventArgs e) { if (e.KeyCode == Keys.F2 && tools.SelectedItems.Count > 0) tools.SelectedItems[0].BeginEdit(); };
        tools.AfterLabelEdit += delegate(object sender, LabelEditEventArgs e) { status.Text = "Renamed " + tools.Items[e.Item].Text + " to " + e.Label; };
        var onTool = new ContextMenuStrip();
        onTool.Items.Add("Lend out", null, delegate { status.Text = "Lent out " + (tools.SelectedItems.Count > 0 ? tools.SelectedItems[0].Text : "nothing"); });
        tools.ContextMenuStrip = onTool;

        var boxes = new ListView { Dock = DockStyle.Fill, View = View.List, CheckBoxes = true };
        for (var tool = 1; tool <= 5; tool++) boxes.Items.Add("Tool " + tool);
        boxes.ItemChecked += delegate(object sender, ItemCheckedEventArgs e) { if (e.Item.Checked) status.Text = "Packed " + e.Item.Text; };

        var inputs = new FlowLayoutPanel { Dock = DockStyle.Fill, FlowDirection = FlowDirection.TopDown };
        var oak = new RadioButton { Text = "Oak", Checked = true };
        var pine = new RadioButton { Text = "Pine" };
        pine.CheckedChanged += delegate { status.Text = pine.Checked ? "Made of pine" : "Made of oak"; };
        var count = new NumericUpDown { Name = "count", AccessibleName = "Count", Maximum = 50 };
        count.ValueChanged += delegate { status.Text = "Count " + count.Value; };
        var letter = new RichTextBox { Name = "letter", Width = 300, Height = 80 };
        inputs.Controls.AddRange(new Control[] { oak, pine, count, letter });

        var tray = new Panel { Dock = DockStyle.Fill };
        var card = new Label { Text = "Card", BackColor = Color.Gold, Size = new Size(60, 30), Location = new Point(10, 10) };
        var grip = Point.Empty;
        card.MouseDown += delegate(object sender, MouseEventArgs e) { grip = e.Location; };
        card.MouseMove += delegate(object sender, MouseEventArgs e) {
            if (e.Button == MouseButtons.Left) card.Location = new Point(card.Left + e.X - grip.X, card.Top + e.Y - grip.Y);
        };
        card.MouseUp += delegate { status.Text = card.Left > 100 ? "Moved Card" : "Card stays"; };
        var parcel = new Label { Text = "Parcel", BackColor = Color.Tan, Size = new Size(60, 30), Location = new Point(10, 60) };
        parcel.MouseMove += delegate(object sender, MouseEventArgs e) {
            if (e.Button != MouseButtons.Left) return;
            // as an app that has to fetch it first
            System.Threading.Thread.Sleep(1000);
            status.Text = "Sent " + parcel.DoDragDrop("Parcel", DragDropEffects.Copy);
        };
        tray.Controls.AddRange(new Control[] { card, parcel });

        var tabs = new TabControl { Dock = DockStyle.Fill };
        tabs.TabPages.Add(Page("Folders", tree));
        tabs.TabPages.Add(Page("Tools", tools));
        tabs.TabPages.Add(Page("Packing", boxes));
        tabs.TabPages.Add(Page("Inputs", inputs));
        tabs.TabPages.Add(Page("Tray", tray));
        Controls.Add(tabs);
        Controls.Add(status);

        Menu = new MainMenu();
        var bench = Menu.MenuItems.Add("&Bench");
        bench.MenuItems.Add("&Empty", delegate { status.Text = "Emptied"; });
        bench.MenuItems.Add("&Open file…", delegate {
            using (var dialog = new OpenFileDialog { Title = "Choose a drawing" }) status.Text = dialog.ShowDialog(this) == DialogResult.OK ? "Opened" : "Nothing chosen";
        });
        Effects.Watch(this);
    }

    static TabPage Page(string name, Control inside) {
        var page = new TabPage(name);
        page.Controls.Add(inside);
        return page;
    }
}
