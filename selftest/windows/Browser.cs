// An app with a browser of its own, which ends later than the app, or stays. Both are this program: the browser is a copy of
// it with another name.
using System;
using System.Diagnostics;
using System.IO;
using System.Threading;
using System.Windows.Forms;

static class Browser {
    static readonly string folder = Environment.GetEnvironmentVariable("WEBVIEW2_USER_DATA_FOLDER");
    static readonly string saved = Path.Combine(folder, "saved");

    static void Main(string[] options) {
        Directory.CreateDirectory(folder);
        if (options[0] == "browser") {
            try { Process.GetProcessById(int.Parse(options[1])).WaitForExit(); } catch (ArgumentException) { }
            Thread.Sleep(300);
            File.WriteAllText(saved, "");
            if (options[2] == "stays") Thread.Sleep(30000);
            return;
        }
        var browser = Path.Combine(Path.GetDirectoryName(Application.ExecutablePath), "msedgewebview2.exe");
        var line = "browser " + Process.GetCurrentProcess().Id + " " + options[0];
        Process.Start(new ProcessStartInfo(browser, line) { UseShellExecute = false, CreateNoWindow = true });
        var form = new Form { Text = "Browser" };
        form.Controls.Add(new Label { AutoSize = true, Text = (File.Exists(saved) ? "Saved in " : "New in ") + folder });
        Application.Run(form);
    }
}
