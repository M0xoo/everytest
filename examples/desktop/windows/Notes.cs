// What Notes.swift is on a Mac, as far as tests can tell. Written for the C# compiler that comes with Windows.
using System;
using System.Drawing;
using System.Reflection;
using System.Runtime.Versioning;
using System.Windows.Forms;

[assembly: AssemblyTitle("Notes")]
[assembly: TargetFramework(".NETFramework,Version=v4.8", FrameworkDisplayName = ".NET Framework 4.8")]

static class Program {
    [STAThread]
    static void Main() {
        Application.EnableVisualStyles();
        Application.SetCompatibleTextRenderingDefault(false);
        Application.Run(new NotesForm());
    }
}

sealed class NotesForm : Form {
    readonly TextBox title = new TextBox { Name = "title", Width = 380 };
    readonly CheckBox pinned = new CheckBox { Name = "pinned", Text = "Pinned", AutoSize = true };
    readonly ComboBox color = new ComboBox { Name = "color", AccessibleName = "Color", DropDownStyle = ComboBoxStyle.DropDownList };
    readonly TrackBar size = new TrackBar { Name = "size", AccessibleName = "Size", Minimum = 8, Maximum = 24, Value = 12, Width = 380 };
    readonly Button add = new Button { Name = "add", Text = "Add", Enabled = false };
    readonly Label summary = new Label { Name = "summary", AutoSize = true };
    readonly Label status = new Label { Name = "status", AutoSize = true, Text = "Ready" };
    readonly ListBox notes = new ListBox { Name = "notes", AccessibleName = "Notes", Width = 380, Height = 160 };
    int count;

    public NotesForm() {
        Text = "Notes";
        ClientSize = new Size(420, 520);
        StartPosition = FormStartPosition.WindowsDefaultLocation;

        color.Items.AddRange(new object[] { "Yellow", "Blue", "Green" });
        color.SelectedIndex = 0;
        for (var idea = 1; idea < 80; idea++) notes.Items.Add("Idea " + idea);

        title.TextChanged += delegate { add.Enabled = title.Text != ""; };
        color.SelectedIndexChanged += delegate { Summarize(); };
        size.ValueChanged += delegate { Summarize(); };
        add.Click += delegate { Add(); };
        notes.DoubleClick += delegate { status.Text = "Opened " + notes.SelectedItem; };
        notes.SelectedIndexChanged += delegate { status.Text = "Chose " + notes.SelectedItem; };
        var inList = new ContextMenuStrip();
        inList.Items.Add("Copy note", null, delegate { status.Text = "Copied " + notes.SelectedItem; });
        notes.ContextMenuStrip = inList;

        var crash = new Button { Text = "Crash" };
        crash.Click += delegate { Environment.FailFast("out of paper"); };
        var second = new Button { Text = "New window", AutoSize = true };
        second.Click += delegate { new SecondForm(this).Show(); };

        var buttons = new FlowLayoutPanel { AutoSize = true, WrapContents = false };
        buttons.Controls.AddRange(new Control[] { add, crash, second });
        var all = new FlowLayoutPanel { Dock = DockStyle.Fill, FlowDirection = FlowDirection.TopDown, WrapContents = false, Padding = new Padding(12) };
        all.Controls.AddRange(new Control[] { new Label { Text = "Title", AutoSize = true }, title, pinned, color, size, buttons, summary, status, notes });

        var edit = new ToolStripMenuItem("&Edit");
        edit.DropDownItems.Add(new ToolStripMenuItem("Select &All", null, delegate { title.SelectAll(); }));
        edit.DropDownItems.Add(new ToolStripMenuItem("&Delete All…", null, delegate { DeleteAll(); }, Keys.Control | Keys.D));
        edit.DropDownItems.Add(new ToolStripMenuItem("Undo") { Enabled = false });
        var menu = new MenuStrip { Name = "menu" };
        menu.Items.Add(edit);

        Controls.Add(all);
        Controls.Add(menu);
        MainMenuStrip = menu;
        Summarize();
        Effects.Watch(this);
    }

    protected override void OnShown(EventArgs e) {
        base.OnShown(e);
        Console.WriteLine("Notes is ready");
    }

    public void Say(string text) { status.Text = text; }

    void Add() {
        notes.Items.Insert(count++, pinned.Checked ? "📌 " + title.Text : title.Text);
        title.Text = "";
        Summarize();
    }

    void DeleteAll() {
        var answer = MessageBox.Show(this, "Delete all notes?", "Notes", MessageBoxButtons.OKCancel, MessageBoxIcon.Warning);
        if (answer != DialogResult.OK) return;
        for (; count > 0; count--) notes.Items.RemoveAt(0);
        Summarize();
    }

    void Summarize() {
        summary.Text = count + " notes, " + color.Text.ToLowerInvariant() + ", size " + size.Value;
    }
}

sealed class SecondForm : Form {
    public SecondForm(NotesForm first) {
        Text = "Second";
        ClientSize = new Size(260, 90);
        StartPosition = FormStartPosition.WindowsDefaultLocation;
        var name = new TextBox { Name = "second", Left = 12, Top = 12, Width = 200 };
        var ask = new Button { Text = "Ask", Left = 12, Top = 44 };
        ask.Click += delegate { first.Say("The second window asked for " + name.Text); };
        Controls.AddRange(new Control[] { name, ask });
    }
}
