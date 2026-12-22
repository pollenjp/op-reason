// A fake op.exe for the Windows tests, compiled with Add-Type -OutputType ConsoleApplication.
//
// Every call appends one JSON line to %FAKE_DIR%\calls.jsonl: the arguments as received, whether OPREASON_PAYLOAD was
// inherited, OP_SERVICE_ACCOUNT_TOKEN, OP_BIOMETRIC_UNLOCK_ENABLED and what its stdin is (GetFileType: char for a
// console or NUL, pipe, disk, none).
//   whoami   writes FAKE_WHOAMI_OUT (when set) and exits with FAKE_WHOAMI_RC (default 1)
//   signout  writes SIGNOUT-OUT / SIGNOUT-ERR and exits 0
//   other    sleeps FAKE_SLEEP_MS, writes FAKE_OUT, copies stdin to stdout byte for byte (unless FAKE_NO_STDIN is set;
//            to the file FAKE_STDIN_FILE instead when that is set), writes FAKE_ERR_TEXT (default "FAKE-ERR") to stderr
//            and exits with FAKE_RC (default 0)
//   --opened <file> <url>   not op's: the click tests register it as the handler of onepassword: URLs; appends the
//            URL and a newline to the file, records no call and exits 0
using System;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;

public static class FakeOp
{
    [DllImport("kernel32.dll")]
    static extern IntPtr GetStdHandle(int which);
    [DllImport("kernel32.dll")]
    static extern uint GetFileType(IntPtr handle);

    static string StdinKind()
    {
        IntPtr h = GetStdHandle(-10);
        if (h == IntPtr.Zero || h == new IntPtr(-1)) return "none";
        switch (GetFileType(h))
        {
            case 1: return "disk";
            case 2: return "char";
            case 3: return "pipe";
            default: return "none";
        }
    }

    static string Env(string name)
    {
        string v = Environment.GetEnvironmentVariable(name);
        return string.IsNullOrEmpty(v) ? null : v;
    }

    static string Json(string s)
    {
        if (s == null) return "null";
        var sb = new StringBuilder("\"");
        foreach (char c in s)
        {
            if (c == '"') sb.Append("\\\"");
            else if (c == '\\') sb.Append("\\\\");
            else if (c < 0x20 || c > 0x7e) sb.AppendFormat("\\u{0:x4}", (int)c);
            else sb.Append(c);
        }
        return sb.Append('"').ToString();
    }

    public static int Main(string[] args)
    {
        if (args.Length >= 3 && args[0] == "--opened")
        {
            File.AppendAllText(args[1], args[2] + "\n", new UTF8Encoding(false));
            return 0;
        }
        string dir = Env("FAKE_DIR") ?? Path.GetTempPath();
        var line = new StringBuilder("{\"args\":[");
        for (int i = 0; i < args.Length; i++)
        {
            if (i > 0) line.Append(',');
            line.Append(Json(args[i]));
        }
        line.Append("],\"payload\":").Append(Environment.GetEnvironmentVariable("OPREASON_PAYLOAD") != null ? "true" : "false");
        line.Append(",\"sa\":").Append(Json(Environment.GetEnvironmentVariable("OP_SERVICE_ACCOUNT_TOKEN")));
        line.Append(",\"bio\":").Append(Json(Environment.GetEnvironmentVariable("OP_BIOMETRIC_UNLOCK_ENABLED")));
        line.Append(",\"stdin\":").Append(Json(StdinKind()));
        line.Append("}\n");
        File.AppendAllText(Path.Combine(dir, "calls.jsonl"), line.ToString(), new UTF8Encoding(false));

        string first = args.Length > 0 ? args[0] : "";
        if (first == "whoami")
        {
            string who = Env("FAKE_WHOAMI_OUT");
            if (who != null) Console.Out.Write(who + "\n");
            return int.Parse(Env("FAKE_WHOAMI_RC") ?? "1");
        }
        if (first == "signout")
        {
            Console.Out.Write("SIGNOUT-OUT\n");
            Console.Error.Write("SIGNOUT-ERR\n");
            return 0;
        }
        string sleep = Env("FAKE_SLEEP_MS");
        if (sleep != null) Thread.Sleep(int.Parse(sleep));
        using (Stream stdout = Console.OpenStandardOutput())
        {
            string text = Env("FAKE_OUT");
            if (text != null)
            {
                byte[] b = Encoding.UTF8.GetBytes(text);
                stdout.Write(b, 0, b.Length);
            }
            if (Env("FAKE_NO_STDIN") == null)
            {
                using (Stream stdin = Console.OpenStandardInput())
                {
                    string copy = Env("FAKE_STDIN_FILE");
                    if (copy != null)
                    {
                        using (Stream file = File.Create(copy)) stdin.CopyTo(file);
                    }
                    else
                    {
                        stdin.CopyTo(stdout);
                    }
                }
            }
            stdout.Flush();
        }
        using (Stream stderr = Console.OpenStandardError())
        {
            byte[] e = Encoding.UTF8.GetBytes((Env("FAKE_ERR_TEXT") ?? "FAKE-ERR") + "\n");
            stderr.Write(e, 0, e.Length);
        }
        return int.Parse(Env("FAKE_RC") ?? "0");
    }
}
