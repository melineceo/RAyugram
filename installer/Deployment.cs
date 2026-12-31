using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.IO.Compression;
using System.Linq;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Text;
using Microsoft.Win32;

namespace RAyugram.Setup {
    // The package manifest is also the uninstall allowlist. Never delete a profile or webview cache.
    internal sealed class Deployment {
        internal const string ProductId = "{40AB17F9-BA72-44D2-B690-4683639110C1}";
        internal const string Client = "rayugram.exe";
        internal const string Uninstaller = "Uninstall.exe";
        internal const string Marker = ".rayugram-install";
        internal static readonly string[] Payload = {
            Client, "ntgcalls.dll", "LICENSE", "ntgcalls/LICENSE", "ntgcalls/README.md",
            "ntgcalls/THIRD_PARTY_NOTICES.md", "article-math-notices.txt", "fonts/LICENSE-APACHE", "NOTICES.md"
        };
        static readonly string[] Owned = Payload.Concat(new[] { Uninstaller, Marker }).ToArray();
        static readonly StringComparer Paths = StringComparer.OrdinalIgnoreCase;
        internal static string Self => Assembly.GetExecutingAssembly().Location;

        internal string Key = @"Software\Microsoft\Windows\CurrentVersion\Uninstall\" + ProductId;
        internal string DefaultPath = Path.Combine(Special(Environment.SpecialFolder.LocalApplicationData), "Programs", "RAyugram");
        internal string Settings = Path.Combine(Special(Environment.SpecialFolder.ApplicationData),
            "AyuGram", "RAyugram", "data", "settings.toml");
        internal string Desktop = Link(Environment.SpecialFolder.DesktopDirectory);
        internal string Startup = Link(Environment.SpecialFolder.Startup);
        internal string Programs = Link(Environment.SpecialFolder.Programs);
        internal string SendTo = Link(Environment.SpecialFolder.SendTo);
        internal bool Russian;
        internal string T(string ru, string en) => Russian ? ru : en;
        static string Special(Environment.SpecialFolder folder) => Environment.GetFolderPath(folder);
        static string Link(Environment.SpecialFolder folder) => Path.Combine(Special(folder), "RAyugram.lnk");

        internal string Registered {
            get {
                using (var key = Registry.CurrentUser.OpenSubKey(Key))
                    return key?.GetValue("InstallLocation") as string;
            }
        }
        static void Safe(string path) {
            try {
                if ((File.GetAttributes(path) & FileAttributes.ReparsePoint) != 0)
                    throw new IOException("Reparse point: " + path);
            } catch (FileNotFoundException) { } catch (DirectoryNotFoundException) { }
        }
        static void SafeTree(string path) {
            for (var dir = new DirectoryInfo(path); dir != null; dir = dir.Parent) Safe(dir.FullName);
        }
        internal static string FileAt(string root, string name) =>
            Path.Combine(root, name.Replace('/', Path.DirectorySeparatorChar));

        internal string Validate(string raw, bool removing = false) {
            string input = raw.Trim().Replace('/', '\\');
            var invalid = new IOException(T("Выберите отдельную локальную папку для RAyugram.",
                "Choose a dedicated local folder for RAyugram."));
            if (input.Length < 4 || input[1] != ':' || input[2] != '\\' || input.IndexOf(':', 2) >= 0
                || !Char.IsLetter(input[0]) || input.Length > 175) throw invalid;
            foreach (var part in input.Substring(3).TrimEnd('\\').Split('\\')) {
                if (part.Length == 0 || part.TrimEnd(' ', '.') != part || part.IndexOfAny(Path.GetInvalidFileNameChars()) >= 0)
                    throw invalid;
            }
            string dir = Path.GetFullPath(input).TrimEnd('\\');
            if (dir.Length < 4 || File.Exists(dir) || new DriveInfo(dir.Substring(0, 3)).DriveType != DriveType.Fixed)
                throw invalid;
            SafeTree(dir);
            var previous = Registered;
            if (!String.IsNullOrEmpty(previous) && !Paths.Equals(previous, dir) && Directory.Exists(previous))
                throw new IOException(T("Сначала удалите предыдущую установку, чтобы сменить папку.",
                    "Uninstall the previous copy before changing the installation folder."));
            string marker = Path.Combine(dir, Marker);
            Safe(marker);
            bool owned = Paths.Equals(dir, previous) && File.Exists(marker)
                && new FileInfo(marker).Length <= 64 && File.ReadAllText(marker) == ProductId;
            if (!owned && (removing || (Directory.Exists(dir) && Directory.EnumerateFileSystemEntries(dir).Any())))
                throw new IOException(T("Выберите пустую папку. Существующие файлы останутся на месте.",
                    "Choose an empty folder. Existing files will be kept."));
            foreach (string folder in new[] { "ntgcalls", "fonts" }) Safe(Path.Combine(dir, folder));
            foreach (var name in Owned) {
                string file = FileAt(dir, name);
                Safe(file);
                if (Directory.Exists(file)) throw invalid;
                if (!File.Exists(file)) continue;
                try {
                    using (new FileStream(file, FileMode.Open, FileAccess.ReadWrite, FileShare.None)) { }
                } catch (IOException) {
                    throw new IOException(T("Закройте RAyugram, в том числе в трее, и повторите попытку.",
                        "Quit RAyugram, including its tray icon, then try again."));
                }
            }
            return dir;
        }

        internal static void Extract(Stream data, string stage) {
            var remaining = new HashSet<string>(Payload, StringComparer.Ordinal);
            long bytes = 0;
            using (var zip = new ZipArchive(data, ZipArchiveMode.Read, true)) {
                foreach (var item in zip.Entries) {
                    if (!remaining.Remove(item.FullName) || item.Length <= 0
                        || item.Length > 512L * 1024 * 1024 || (bytes += item.Length) > 768L * 1024 * 1024)
                        throw new InvalidDataException("RAyugram package manifest");
                    string path = FileAt(stage, item.FullName);
                    Directory.CreateDirectory(Path.GetDirectoryName(path));
                    using (var source = item.Open())
                    using (var output = new FileStream(path, FileMode.CreateNew, FileAccess.Write, FileShare.None)) {
                        source.CopyTo(output);
                        if (output.Length != item.Length) throw new InvalidDataException("RAyugram package size");
                    }
                }
            }
            if (remaining.Count != 0) throw new InvalidDataException("RAyugram package incomplete");
        }

        static bool Shortcut(string link, string target, string args, bool create) {
            if (!Path.IsPathRooted(link)) return false;
            Safe(link);
            if (!create && !File.Exists(link)) return false;
            if (create) Directory.CreateDirectory(Path.GetDirectoryName(link));
            object shell = null, item = null;
            try {
                shell = Activator.CreateInstance(Type.GetTypeFromProgID("WScript.Shell", true));
                item = ((dynamic)shell).CreateShortcut(link);
                dynamic shortcut = item;
                if (create) {
                    shortcut.TargetPath = target;
                    shortcut.Arguments = args;
                    shortcut.Description = "RAyugram Desktop";
                    shortcut.WorkingDirectory = Path.GetDirectoryName(target);
                    shortcut.IconLocation = target + ",0";
                    shortcut.Save();
                }
                return Paths.Equals((string)shortcut.TargetPath, target) && (string)shortcut.Arguments == args;
            } finally {
                if (item != null) Marshal.FinalReleaseComObject(item);
                if (shell != null) Marshal.FinalReleaseComObject(shell);
            }
        }
        internal static bool Matches(string link, string target, string args) {
            try { return Shortcut(link, target, args, false); } catch { return false; }
        }

        // Each mutation has an inverse. Existing shortcuts pointing elsewhere are never overwritten.
        sealed class Changes : IDisposable {
            internal readonly Stack<Action> Undo = new Stack<Action>();
            internal readonly List<string> Trash = new List<string>();
            public void Dispose() {
                if (Undo.Count > 0) {
                    while (Undo.Count > 0) { try { Undo.Pop()(); } catch (IOException) { } catch (UnauthorizedAccessException) { } }
                } else {
                    foreach (string file in Trash) TryDelete(file);
                }
            }
            internal void Remove(string path, string backup) {
                if (!File.Exists(path)) return;
                File.Move(path, backup);
                Undo.Push(() => File.Move(backup, path));
                Trash.Add(backup);
            }
            internal void Configure(string path, string target, string args, bool enabled) {
                bool exists = File.Exists(path);
                if (exists && !Matches(path, target, args)) {
                    if (enabled) throw new IOException("RAyugram.lnk: " + path);
                    return;
                }
                if (exists == enabled) return;
                var tmp = Path.Combine(Path.GetDirectoryName(path), "RAyugram-" + Guid.NewGuid().ToString("N") + ".lnk");
                if (!enabled) { Remove(path, tmp); return; }
                try {
                    if (!Shortcut(tmp, target, args, true) || !Matches(tmp, target, args)) throw new IOException(path);
                    File.Move(tmp, path);
                    Undo.Push(() => File.Delete(path));
                } finally { TryDelete(tmp); }
            }
        }

        internal static void TryDelete(string file) {
            try { Safe(file); File.Delete(file); } catch (IOException) { } catch (UnauthorizedAccessException) { }
        }
        internal static void Empty(string folder) {
            try { Safe(folder); Directory.Delete(folder, false); } catch (IOException) { } catch (UnauthorizedAccessException) { }
        }
        internal static void CleanStage(string folder) {
            if (!Directory.Exists(folder)) return;
            SafeTree(folder);
            foreach (string sub in new[] { "ntgcalls", "fonts" }) Safe(Path.Combine(folder, sub));
            foreach (string name in Owned) TryDelete(FileAt(folder, name));
            Empty(Path.Combine(folder, "ntgcalls"));
            Empty(Path.Combine(folder, "fonts"));
            Empty(folder);
        }

        void Register(string dir) {
            string exe = Path.Combine(dir, Client);
            using (var key = Registry.CurrentUser.CreateSubKey(Key)) {
                key.SetValue("DisplayName", "RAyugram Desktop");
                key.SetValue("Publisher", "Hackerstone");
                key.SetValue("DisplayIcon", "\"" + exe + "\",0");
                key.SetValue("DisplayVersion", Build.Version);
                key.SetValue("URLInfoAbout", "https://github.com/melineceo/RAyugram");
                key.SetValue("HelpLink", "https://github.com/melineceo/RAyugram/issues");
                key.SetValue("NoModify", 1, RegistryValueKind.DWord);
                key.SetValue("NoRepair", 1, RegistryValueKind.DWord);
                key.SetValue("EstimatedSize", (int)(Owned.Sum(n => new FileInfo(FileAt(dir, n)).Length) / 1024));
                key.SetValue("UninstallString", "\"" + Path.Combine(dir, Uninstaller) + "\" --uninstall");
                key.SetValue("InstallLocation", dir);
            }
        }

        internal void Install(string destination, Stream package, bool desktop, bool tray, bool startup) {
            string dir = Validate(destination);
            bool existed = Directory.Exists(dir);
            var stage = Path.Combine(Path.GetDirectoryName(dir), ".rayugram-" + Guid.NewGuid().ToString("N"));
            Directory.CreateDirectory(stage);
            try {
                SafeTree(stage);
                Extract(package, stage);
                File.Copy(Self, Path.Combine(stage, Uninstaller));
                File.WriteAllText(Path.Combine(stage, Marker), ProductId, new UTF8Encoding(false));
                Validate(dir);
                using (var change = new Changes()) {
                    Directory.CreateDirectory(dir);
                    foreach (var name in Owned) {
                        var path = FileAt(dir, name);
                        Directory.CreateDirectory(Path.GetDirectoryName(path));
                        change.Remove(path, Path.Combine(stage, "backup-" + change.Trash.Count));
                        File.Move(FileAt(stage, name), path);
                        change.Undo.Push(() => File.Delete(path));
                    }
                    string target = Path.Combine(dir, Client);
                    change.Configure(Desktop, target, "", desktop);
                    change.Configure(Startup, target, "-autostart", startup);
                    // The client owns its Start Menu shortcut and AppUserModelID.
                    if (!tray && !File.Exists(Settings)) {
                        Directory.CreateDirectory(Path.GetDirectoryName(Settings));
                        SafeTree(Path.GetDirectoryName(Settings));
                        using (var outFile = new FileStream(Settings, FileMode.CreateNew, FileAccess.Write, FileShare.None))
                        using (var writer = new StreamWriter(outFile, new UTF8Encoding(false))) {
                            change.Undo.Push(() => File.Delete(Settings));
                            writer.WriteLine("[desktop]");
                            writer.WriteLine("mode = \"WindowOnly\"");
                        }
                    }
                    Register(dir);
                    change.Undo.Clear();
                }
            } finally {
                CleanStage(stage);
                if (!existed) {
                    Empty(Path.Combine(dir, "ntgcalls"));
                    Empty(Path.Combine(dir, "fonts"));
                    Empty(dir);
                }
            }
        }

        internal void Uninstall() {
            var dir = Validate(Registered ?? "", true);
            var target = Path.Combine(dir, Client);
            using (var change = new Changes()) {
                change.Configure(Desktop, target, "", false);
                change.Configure(Startup, target, "-autostart", false);
                change.Configure(Programs, target, "", false);
                change.Configure(SendTo, target, "--", false);
                foreach (var name in Owned) {
                    var path = FileAt(dir, name);
                    change.Remove(path, path + "." + Guid.NewGuid().ToString("N") + ".old");
                }
                Registry.CurrentUser.DeleteSubKey(Key, false);
                change.Undo.Clear();
            }
            Empty(Path.Combine(dir, "ntgcalls"));
            Empty(Path.Combine(dir, "fonts"));
            Empty(dir);
        }
    }
}
