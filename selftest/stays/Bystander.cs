// Somebody else at this computer, who does not know of EveryTest: writes in a window of their own, and notes what changes around it.
using System;
using System.Diagnostics;
using System.Drawing;
using System.Runtime.InteropServices;
using System.Threading;
using System.Windows.Forms;

sealed class Bystander : Form {
    readonly TextBox text = new TextBox { Multiline = true, Dock = DockStyle.Fill };
    string before = "";

    Bystander(bool isWatching) {
        Text = "Bystander";
        Controls.Add(text);
        var timer = new System.Windows.Forms.Timer { Interval = isWatching ? 20 : 1000, Enabled = true };
        timer.Tick += delegate { if (isWatching) Look(); else Environment.Exit(0); };
        if (isWatching) new Thread(Listen) { IsBackground = true }.Start();
    }

    void Listen() {
        while (Console.In.ReadLine() != null) BeginInvoke((Action)TakeFront);
        Environment.Exit(0);
    }

    protected override void OnShown(EventArgs e) { base.OnShown(e); TakeFront(); }

    void TakeFront() {
        SetForegroundWindow(Handle);
        text.Focus();
    }

    void Look() {
        uint front;
        GetWindowThreadProcessId(GetForegroundWindow(), out front);
        var mouse = Cursor.Position;
        var running = Process.GetProcessesByName("Notes").Length;
        var now = string.Format("\"front\":{0},\"mouse\":[{1},{2}],\"running\":{3},\"text\":\"{4}\"", front, mouse.X, mouse.Y, running, text.Text);
        if (now != before) Console.WriteLine("{\"at\":" + (long)(DateTime.UtcNow - new DateTime(1970, 1, 1)).TotalMilliseconds + "," + now + "}");
        before = now;
    }

    static void Press() {
        const string keys = "asdfhgzx";
        var isOver = false;
        new Thread(() => { while (Console.In.ReadLine() != null) { } isOver = true; }) { IsBackground = true }.Start();
        var sent = "";
        while (!Volatile.Read(ref isOver)) {
            var letter = keys[sent.Length % keys.Length];
            var key = (byte)char.ToUpperInvariant(letter);
            keybd_event(key, 0, 0, UIntPtr.Zero);
            keybd_event(key, 0, 2, UIntPtr.Zero);
            sent += letter;
            Thread.Sleep(50);
        }
        Console.WriteLine(sent);
    }

    [STAThread]
    static void Main(string[] args) {
        if (args[0] == "move") Cursor.Position = new Point(Cursor.Position.X + 40, Cursor.Position.Y + 40);
        else if (args[0] == "keys") Press();
        else Application.Run(new Bystander(args[0] == "watch"));
    }

    [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] static extern bool SetForegroundWindow(IntPtr window);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr window, out uint process);
    [DllImport("user32.dll")] static extern void keybd_event(byte key, byte scan, uint flags, UIntPtr extra);
}
