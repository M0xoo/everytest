// Writes down what happens in an app, for comparisons that do not trust what a tool says it did: only where EFFECTS names a folder.
using System;
using System.IO;
using System.Windows.Forms;

static class Effects {
    static readonly string folder = Environment.GetEnvironmentVariable("EFFECTS");
    static readonly string file = string.IsNullOrEmpty(folder) ? null : Path.Combine(folder, Guid.NewGuid() + ".log");

    public static void Tell(string line) {
        if (file != null) File.AppendAllText(file, line.Replace("\r", "").Replace("\n", "\\n") + "\n");
    }

    // Lines with a = say where something is by now. Of those that follow each other only the last one counts.
    public static void Watch(Control control) {
        if (file == null) return;
        var name = control.Name != "" ? control.Name : control.Text;
        if (control is ButtonBase) control.Click += delegate { Tell("clicked " + name); };
        if (control is CheckBox) ((CheckBox)control).CheckedChanged += delegate { Tell(name + " is " + ((CheckBox)control).Checked); };
        if (control is ComboBox) ((ComboBox)control).SelectedIndexChanged += delegate { Tell("chose " + control.Text + " of " + name); };
        if (control is TrackBar) ((TrackBar)control).ValueChanged += delegate { Tell("value of " + name + "=" + ((TrackBar)control).Value); };
        if (control is TabControl) ((TabControl)control).SelectedIndexChanged += delegate { Tell("tab " + ((TabControl)control).SelectedTab.Text); };
        if (control is Label) control.TextChanged += delegate { Tell(name + " says " + control.Text); };
        if (control is TextBoxBase) {
            control.TextChanged += delegate { Tell("text of " + name + "=" + control.Text); };
            control.KeyDown += delegate(object sender, KeyEventArgs e) {
                if (e.KeyCode == Keys.Back || e.KeyCode == Keys.Enter || e.KeyCode == Keys.Home) Tell("key " + e.KeyData + " in " + name);
            };
        }
        if (control is ListBox) Follow("place of " + name, () => ((ListBox)control).TopIndex);
        if (control is ListView) Follow("place of " + name, () => {
            var list = (ListView)control;
            return list.IsHandleCreated && list.TopItem != null ? list.TopItem.Index : 0;
        });
        if (control is MenuStrip) foreach (ToolStripMenuItem menu in ((MenuStrip)control).Items) Watch(menu.DropDown);
        if (control.ContextMenuStrip != null) Watch(control.ContextMenuStrip);
        foreach (Control inside in control.Controls) Watch(inside);
    }

    // Before the item does what it is for, which may take until a dialog is closed.
    static void Watch(ToolStrip menu) { menu.ItemClicked += delegate(object sender, ToolStripItemClickedEventArgs e) { Tell("menu " + e.ClickedItem.Text); }; }

    // Lists do not say that they were scrolled.
    static void Follow(string name, Func<int> place) {
        var last = place();
        var timer = new Timer { Interval = 20, Enabled = true };
        timer.Tick += delegate {
            var now = place();
            if (now != last) Tell(name + "=" + now);
            last = now;
        };
    }
}
