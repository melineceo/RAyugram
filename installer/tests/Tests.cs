using System;
using System.IO;
using System.IO.Compression;
using System.Linq;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using Microsoft.Win32;

namespace RAyugram.Setup {
    internal static class Tests {
        static int checks;
        static void Assert(bool ok, string name) {
            if (!ok) throw new Exception("Failed: " + name);
            ++checks;
        }
        static void Reject(Action action, string name) {
            try { action(); } catch (IOException) { ++checks; return; }
              catch (InvalidDataException) { ++checks; return; }
            throw new Exception("Accepted: " + name);
        }

        static void Render(Wizard wizard, string file) {
            var element = wizard.C<Border>("Card");
            var bounds = new Size(element.Width, element.Height);
            element.Measure(bounds);
            element.Arrange(new Rect(bounds));
            element.UpdateLayout();
            var bitmap = new RenderTargetBitmap((int)bounds.Width, (int)bounds.Height, 96, 96, PixelFormats.Pbgra32);
            bitmap.Render(element);
            var encoder = new PngBitmapEncoder();
            encoder.Frames.Add(BitmapFrame.Create(bitmap));
            using (var output = File.Create(file)) encoder.Save(output);
        }

        static MemoryStream Malformed(string extra) {
            var bytes = new MemoryStream();
            using (var zip = new ZipArchive(bytes, ZipArchiveMode.Create, true)) {
                foreach (var name in new[] { Deployment.Client, extra }) {
                    using (var entry = zip.CreateEntry(name).Open()) entry.WriteByte(1);
                }
            }
            bytes.Position = 0;
            return bytes;
        }

        static void Run(Deployment pc, string dir, string bundle, string output) {
            string target = pc.DefaultPath;
            var wizard = new Wizard(pc, false);
            Assert(wizard.C<CheckBox>("Desktop").IsChecked == true, "desktop default");
            Assert(wizard.C<CheckBox>("Tray").IsChecked == true, "tray default");
            Assert(wizard.C<CheckBox>("Startup").IsChecked == false, "no startup by default");
            Assert(wizard.C<TextBox>("Folder").Text == target, "path");
            Assert(wizard.C<Button>("Action").Content.ToString() == "Установить", "Russian");
            wizard.C<TextBox>("Folder").Text = @"C:\Users\Alex\AppData\Local\Programs\RAyugram";
            Render(wizard, Path.Combine(output, "setup-ru.png"));
            wizard.C<Button>("Language").RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
            Assert(wizard.C<Button>("Action").Content.ToString() == "Install", "language switch");
            Render(wizard, Path.Combine(output, "setup-en.png"));
            wizard.C<Button>("Language").RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
            Assert(wizard.C<TextBox>("Folder").Text.EndsWith(@"Programs\RAyugram"), "user input preserved");
            wizard.Window.Close();

            string backup = Path.Combine(dir, "personal.txt");
            File.WriteAllText(backup, "preserve");
            Reject(() => pc.Validate(dir), "non-empty directory");
            Reject(() => pc.Validate(@"C:\"), "root drive");
            Reject(() => pc.Validate(@"C:\..\Windows"), "parent traversal");
            Reject(() => pc.Validate(@"\\server\share"), "network path");
            Reject(() => pc.Validate(@"D:\app:ads"), "stream");
            Reject(() => pc.Validate("folder"), "relative path");
            Reject(() => pc.Validate(target, true), "unregistered removal");

            using (var f = File.OpenRead(bundle)) {
                Transfer.VerifyPackage(f, Build.Bytes, Build.Digest);
                Assert(f.Position == 0, "hash check resets stream");
                Reject(() => Transfer.VerifyPackage(f, Build.Bytes + 1, Build.Digest), "truncated package");
                Reject(() => Transfer.VerifyPackage(f, Build.Bytes, new string('0', 64)), "wrong SHA-256");
            }
            foreach (var extra in new[] { "../personal.txt", "unknown", Deployment.Client, "ntgcalls.dll" }) {
                var stage = Path.Combine(dir, "invalid");
                Directory.CreateDirectory(stage);
                using (var bad = Malformed(extra))
                    Reject(() => Deployment.Extract(bad, stage), "bad archive: " + extra);
                Deployment.CleanStage(stage);
            }
            Assert(File.ReadAllText(backup) == "preserve", "no traversal");

            using (var f = File.OpenRead(bundle)) pc.Install(target, f, true, false, true);
            string app = Path.Combine(target, Deployment.Client);
            var marker = Path.Combine(target, Deployment.Marker);
            Assert(pc.Registered == target && File.Exists(marker), "registration");
            Assert(Deployment.Matches(pc.Desktop, app, ""), "desktop shortcut");
            Assert(Deployment.Matches(pc.Startup, app, "-autostart"), "startup arguments");
            Assert(File.ReadAllText(pc.Settings).Contains("WindowOnly"), "tray opt-out");
            Assert(Deployment.Payload.All(name => File.Exists(Deployment.FileAt(target, name))), "complete package");
            Reject(() => pc.Validate(Path.Combine(dir, "different")), "move existing installation");
            File.WriteAllText(pc.Settings, "kept");
            string other = Path.Combine(target, "notes.txt");
            File.WriteAllText(other, "untouched");
            var update = new Wizard(pc, false);
            Assert(update.C<TextBox>("Folder").IsReadOnly && !update.C<CheckBox>("Tray").IsEnabled,
                "upgrade preserves settings");
            update.Window.Close();
            using (var locked = File.OpenRead(app)) Reject(() => pc.Validate(target), "file in use");
            using (var f = File.OpenRead(bundle)) pc.Install(target, f, false, true, false);
            Assert(!File.Exists(pc.Desktop) && !File.Exists(pc.Startup), "shortcut removal");
            Assert(File.ReadAllText(pc.Settings) == "kept", "profile preserved during update");
            File.WriteAllText(pc.Desktop, "foreign");
            File.WriteAllText(app, "previous");
            using (var f = File.OpenRead(bundle))
                Reject(() => pc.Install(target, f, true, true, false), "foreign shortcut");
            Assert(File.ReadAllText(app) == "previous", "rollback restores previous app");
            Assert(File.ReadAllText(pc.Desktop) == "foreign", "foreign shortcut preserved");
            File.WriteAllText(marker, "wrong");
            Reject(pc.Uninstall, "wrong product ID");
            File.WriteAllText(marker, Deployment.ProductId);
            var uninstall = new Wizard(pc, true);
            Assert(uninstall.C<Button>("Action").Content.ToString() == "Удалить", "removal confirmation");
            uninstall.Window.Close();
            pc.Uninstall();
            Assert(pc.Registered == null && !File.Exists(app), "uninstalled");
            Assert(File.ReadAllText(other) == "untouched" && File.ReadAllText(pc.Desktop) == "foreign"
                && File.ReadAllText(pc.Settings) == "kept", "uninstall retains user files");
            Assert(!Directory.EnumerateDirectories(dir, ".rayugram-*").Any(), "transaction cleanup");
            Console.WriteLine("Microsoft runtime detection: VC++ = " + Transfer.VisualCpp() + ", WebView2 = " + Transfer.WebView());
        }

        [STAThread]
        static int Main(string[] args) {
            string output = Path.GetDirectoryName(Path.GetFullPath(args[0]));
            string id = Guid.NewGuid().ToString("N");
            string dir = Path.Combine(output, "test-" + id);
            Directory.CreateDirectory(dir);
            var pc = new Deployment {
                Key = @"Software\RAyugram-Setup-Test-" + id, Russian = true,
                DefaultPath = Path.Combine(dir, "Пример пути", "RAyugram"),
                Desktop = Path.Combine(dir, "desktop.lnk"), Startup = Path.Combine(dir, "startup.lnk"),
                Programs = Path.Combine(dir, "programs.lnk"), SendTo = Path.Combine(dir, "send-to.lnk"),
                Settings = Path.Combine(dir, "settings.toml")
            };
            try {
                Run(pc, dir, args[0], output);
                foreach (string file in args.Skip(1)) {
                    Transfer.VerifyMicrosoft(file);
                    Assert(true, Path.GetFileName(file));
                }
                bool blocked = false;
                try { Transfer.VerifyMicrosoft(Deployment.Self); } catch (System.Security.Cryptography.CryptographicException) { blocked = true; }
                Assert(blocked, "unsigned dependency rejected");
                Console.WriteLine("Installer checks passed: " + checks);
                return 0;
            } catch (Exception e) {
                Console.Error.WriteLine(e.ToString());
                return 1;
            } finally {
                Registry.CurrentUser.DeleteSubKey(pc.Key, false);
                if (Directory.GetParent(dir).FullName == output && Path.GetFileName(dir) == "test-" + id)
                    Directory.Delete(dir, true);
            }
        }
    }
}
