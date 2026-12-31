using System;
using System.ComponentModel;
using System.Diagnostics;
using System.Globalization;
using System.IO;
using System.Net;
using System.Net.Http;
using System.Reflection;
using System.Security.Cryptography;
using System.Threading;
using System.Threading.Tasks;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Markup;
using System.Windows.Media;
using System.Windows.Media.Imaging;

[assembly: AssemblyTitle("RAyugram Desktop Setup")]
[assembly: AssemblyProduct("RAyugram Desktop")]
[assembly: AssemblyCompany("Hackerstone")]
[assembly: AssemblyVersion(RAyugram.Setup.Build.Version)]
[assembly: AssemblyFileVersion(RAyugram.Setup.Build.Version)]

namespace RAyugram.Setup {
    internal sealed class Wizard {
        internal readonly Window Window;
        readonly Deployment pc;
        readonly bool uninstall;
        readonly bool existing;
        bool busy, completed, failed, restart;
        CancellationTokenSource cancellation;
        bool AllowCancel => cancellation != null && C<Button>("Cancel").IsEnabled;
        internal T C<T>(string name) where T : class => (T)Window.FindName(name);
        string T(string ru, string en) => pc.T(ru, en);

        static Stream Resource(string name) => Assembly.GetExecutingAssembly().GetManifestResourceStream(name);
        static object Xaml(string name) {
            using (var stream = Resource(name)) return XamlReader.Load(stream);
        }
        static ImageSource Logo() {
            using (var stream = Resource("logo.png")) {
                var image = BitmapFrame.Create(stream, BitmapCreateOptions.PreservePixelFormat, BitmapCacheOption.OnLoad);
                image.Freeze();
                return image;
            }
        }

        internal Wizard(Deployment computer, bool remove) {
            pc = computer;
            uninstall = remove;
            Window = (Window)Xaml("Window.xaml");
            var header = (FrameworkElement)Xaml("Brand.xaml");
            Window.Icon = Logo();
            ((Image)header.FindName("Logo")).Source = Window.Icon;
            C<ContentControl>("Header").Content = header;
            header.MouseLeftButtonDown += (s, e) => {
                if (e.LeftButton == MouseButtonState.Pressed) Window.DragMove();
            };
            double scale = Math.Min((SystemParameters.WorkArea.Height - 16) / 570,
                (SystemParameters.WorkArea.Width - 16) / 666);
            if (scale > 0 && scale < 1) C<Border>("Card").LayoutTransform = new ScaleTransform(scale, scale);
            var dir = pc.Registered;
            existing = !String.IsNullOrEmpty(dir) && Directory.Exists(dir);
            C<TextBox>("Folder").Text = existing ? dir : pc.DefaultPath;
            if (existing) {
                string exe = Path.Combine(dir, Deployment.Client);
                C<CheckBox>("Desktop").IsChecked = Deployment.Matches(pc.Desktop, exe, "");
                C<CheckBox>("Startup").IsChecked = Deployment.Matches(pc.Startup, exe, "-autostart");
                C<TextBox>("Folder").IsReadOnly = true;
                C<Button>("Browse").IsEnabled = false;
            }
            if (File.Exists(pc.Settings)) {
                C<CheckBox>("Tray").IsEnabled = false;
                C<CheckBox>("Tray").IsChecked = null;
            }
            C<TextBlock>("Version").Text = "v" + Build.Version;
            C<Button>("Language").Click += (s, e) => { pc.Russian = !pc.Russian; Localize(); };
            C<Button>("Browse").Click += (s, e) => ChooseFolder();
            C<Button>("Close").Click += (s, e) => Window.Close();
            C<Button>("Cancel").Click += (s, e) => Window.Close();
            C<Button>("Action").Click += async (s, e) => await Primary();
            Window.PreviewKeyDown += (s, e) => { if (e.Key == Key.Escape) { e.Handled = true; Window.Close(); } };
            Window.Closing += (s, e) => {
                if (!busy) return;
                e.Cancel = true;
                if (AllowCancel) {
                    cancellation.Cancel();
                    CanCancel(false);
                    C<TextBlock>("Detail").Text = T("Отмена загрузки…", "Cancelling download…");
                }
            };
            Localize();
        }

        void ChooseFolder() {
            using (var choose = new System.Windows.Forms.FolderBrowserDialog {
                Description = T("Выберите папку для RAyugram", "Choose a folder for RAyugram"),
                SelectedPath = C<TextBox>("Folder").Text,
                ShowNewFolderButton = true
            }) {
                if (choose.ShowDialog() == System.Windows.Forms.DialogResult.OK) {
                    var dir = choose.SelectedPath;
                    C<TextBox>("Folder").Text = String.Equals(Path.GetFileName(dir), "RAyugram", StringComparison.OrdinalIgnoreCase)
                        ? dir : Path.Combine(dir, "RAyugram");
                }
            }
        }
        void Show(string name, bool visible) => C<UIElement>(name).Visibility = visible ? Visibility.Visible : Visibility.Collapsed;
        void CanCancel(bool value) {
            C<Button>("Close").IsEnabled = value;
            C<Button>("Cancel").IsEnabled = value;
        }

        void Localize() {
            C<Button>("Language").Content = T("EN", "RU");
            C<Button>("Language").ToolTip = T("English", "Русский");
            AutomationProperties.SetName(C<Button>("Close"), T("Закрыть", "Close"));
            C<Button>("Close").ToolTip = T("Закрыть", "Close");
            C<Button>("Cancel").Content = T("Отмена", "Cancel");
            C<Button>("Browse").Content = T("Обзор…", "Browse…");
            C<Label>("Destination").Content = T("Папка установки", "Installation folder");
            C<CheckBox>("Desktop").Content = T("Создать ярлык на рабочем столе", "Create a desktop shortcut");
            C<CheckBox>("Tray").Content = C<CheckBox>("Tray").IsEnabled
                ? T("Показывать значок в трее", "Show the system tray icon")
                : T("Сохранить текущие настройки трея", "Keep your existing tray settings");
            if (!C<CheckBox>("Tray").IsEnabled) C<CheckBox>("Tray").IsChecked = true;
            C<CheckBox>("Startup").Content = T("Запускать при входе в Windows", "Start when I sign in to Windows");
            C<CheckBox>("Launch").Content = T("Запустить RAyugram", "Launch RAyugram");
            bool vc = Transfer.VisualCpp(), web = Transfer.WebView();
            string missing = !vc && !web ? "Visual C++ x64, WebView2" : vc ? "WebView2" : "Visual C++ x64";
            C<TextBlock>("Components").Text = vc && web
                ? T("Microsoft Visual C++ и WebView2 уже установлены.", "Microsoft Visual C++ and WebView2 are already installed.")
                : T("Загрузим с сайта Microsoft и установим " + missing + ". Может потребоваться подтверждение Windows.",
                    "Setup will download and install " + missing + " from Microsoft. Windows may ask for confirmation.");
            Show("Form", !uninstall && !completed);
            Show("Status", uninstall || completed);
            Show("Track", false);
            Show("Launch", completed && !uninstall && !restart);
            Show("Cancel", !completed);
            var heading = C<TextBlock>("Heading");
            var action = C<Button>("Action");
            var detail = C<TextBlock>("Detail");
            detail.Foreground = new SolidColorBrush(Color.FromRgb(196, 216, 239));
            C<TextBlock>("ProgressText").Text = "";
            C<TextBlock>("Size").Text = uninstall || completed ? "RAyugram Desktop"
                : T("Загрузка ", "Download ") + (Build.Bytes / 1048576.0).ToString("0.0",
                    pc.Russian ? CultureInfo.GetCultureInfo("ru-RU") : CultureInfo.InvariantCulture) + T(" МБ", " MB") + "   ·   SHA-256";
            if (completed) {
                heading.Text = uninstall ? T("RAyugram удалён", "RAyugram was removed")
                    : T("Всё готово", "Ready to go");
                detail.Text = uninstall
                    ? T("Ваши настройки, сессии и локальная история остались на компьютере.",
                        "Your settings, sign-in sessions and local history remain on this computer.")
                    : restart ? T("RAyugram установлен. Перезагрузите Windows перед запуском.",
                        "RAyugram is installed. Restart Windows before launching the app.")
                    : T("RAyugram Desktop установлен в папку", "RAyugram Desktop is installed in") + "\n" + C<TextBox>("Folder").Text;
                action.Content = T("Готово", "Finish");
            } else if (uninstall) {
                heading.Text = T("Удалить RAyugram?", "Remove RAyugram?");
                detail.Text = T("Удалятся только файлы приложения и его ярлыки. Настройки, сессии и локальная история сохранятся.",
                    "Setup will remove the app and its shortcuts. Your settings, sessions and local history will stay on this PC.")
                    + "\n\n" + pc.Registered;
                action.Content = T("Удалить", "Remove");
            } else {
                heading.Text = existing ? T("Обновление приложения", "Update RAyugram") : T("Установка приложения", "Install RAyugram");
                action.Content = existing ? T("Обновить", "Update") : T("Установить", "Install");
            }
        }

        void Progress(string detail, double fraction, bool cancelable) {
            if (cancellation.IsCancellationRequested) return;
            C<TextBlock>("Detail").Text = detail;
            C<Border>("Fill").Width = Math.Min(1, Math.Max(0, fraction)) * 600;
            C<TextBlock>("ProgressText").Text = fraction.ToString("P0");
            CanCancel(cancelable);
        }
        void Report(string detail, double fraction, bool cancelable) =>
            Window.Dispatcher.Invoke(() => Progress(detail, fraction, cancelable));

        async Task Setup(string dir, bool desktop, bool tray, bool startup, CancellationToken token) {
            string temp = Path.Combine(Path.GetTempPath(), "RAyugram-" + Guid.NewGuid().ToString("N"));
            Directory.CreateDirectory(temp);
            var archive = Path.Combine(temp, "client.package");
            var vcPath = Path.Combine(temp, "vc_redist.x64.exe");
            var webPath = Path.Combine(temp, "MicrosoftEdgeWebview2Setup.exe");
            try {
                dir = pc.Validate(dir);
                string download = T("Загружаем RAyugram с GitHub…", "Downloading RAyugram from GitHub…");
                Report(download, 0, true);
                await Transfer.Download(Build.Url, archive, Build.Bytes, x => Report(download, x * 0.68, true), token);
                Report(T("Проверяем SHA-256…", "Verifying SHA-256…"), .69, true);
                using (var package = new FileStream(archive, FileMode.Open, FileAccess.Read, FileShare.Read)) {
                    Transfer.VerifyPackage(package, Build.Bytes, Build.Digest);
                    foreach (bool vc in new[] { true, false }) {
                        if (vc ? Transfer.VisualCpp() : Transfer.WebView()) continue;
                        string file = vc ? vcPath : webPath;
                        string name = vc ? "Microsoft Visual C++" : "Microsoft Edge WebView2";
                        string info = T("Загружаем ", "Downloading ") + name + "…";
                        double start = vc ? .70 : .81;
                        Report(info, start, true);
                        await Transfer.Download(vc ? Transfer.VC : Transfer.Edge, file, 0,
                            x => Report(info, start + .09 * x, true), token);
                        Report(T("Проверяем подпись и устанавливаем ", "Verifying the signature and installing ") + name + "…",
                            start + .1, false);
                        token.ThrowIfCancellationRequested();
                        restart |= Transfer.RunDependency(file, vc);
                    }
                    Report(T("Устанавливаем приложение…", "Installing the app…"), .93, false);
                    token.ThrowIfCancellationRequested();
                    pc.Install(dir, package, desktop, tray, startup);
                }
            } finally {
                Deployment.TryDelete(archive);
                Deployment.TryDelete(vcPath);
                Deployment.TryDelete(webPath);
                Deployment.Empty(temp);
            }
        }

        async Task Primary() {
            if (busy) return;
            if (failed) {
                failed = false;
                C<Button>("Language").IsEnabled = true;
                Localize();
                return;
            }
            if (completed) {
                if (!uninstall && !restart && C<CheckBox>("Launch").IsChecked == true) {
                    var dir = pc.Registered;
                    try {
                        Process.Start(new ProcessStartInfo(Path.Combine(dir, Deployment.Client)) {
                            WorkingDirectory = dir, UseShellExecute = false
                        });
                    } catch (Exception ex) {
                        MessageBox.Show(Window, ex.Message, Window.Title, MessageBoxButton.OK, MessageBoxImage.Warning);
                    }
                }
                Window.Close();
                return;
            }
            busy = true;
            cancellation = new CancellationTokenSource();
            Show("Form", false);
            Show("Status", true);
            Show("Track", true);
            Show("Action", false);
            C<Button>("Language").IsEnabled = false;
            var token = cancellation.Token;
            try {
                if (uninstall) {
                    Progress(T("Удаляем файлы приложения…", "Removing application files…"), .45, false);
                    await Task.Run(() => pc.Uninstall());
                } else {
                    var path = C<TextBox>("Folder").Text;
                    bool desktop = C<CheckBox>("Desktop").IsChecked == true;
                    bool tray = C<CheckBox>("Tray").IsChecked != false;
                    bool startup = C<CheckBox>("Startup").IsChecked == true;
                    Progress(T("Проверяем папку…", "Checking the folder…"), 0, true);
                    await Task.Run(() => Setup(path, desktop, tray, startup, token));
                }
                completed = true;
            } catch (Exception e) {
                if (!token.IsCancellationRequested) {
                    failed = true;
                    Show("Track", false);
                    C<TextBlock>("Heading").Text = uninstall ? T("Ошибка удаления", "Removal failed") : T("Ошибка установки", "Setup failed");
                    var explanation = e is HttpRequestException || e is OperationCanceledException || e is WebException
                        ? T("Проверьте интернет и доступ к GitHub и Microsoft.", "Check access to GitHub and Microsoft.")
                        : e is InvalidDataException || e is CryptographicException
                        ? T("Файл не прошёл проверку. Загрузите установщик из Releases ещё раз.", "File verification failed. Download a new installer from Releases.")
                        : T("Проверьте папку и права доступа.", "Check the installation folder and access permissions.");
                    C<TextBlock>("Detail").Text = explanation + "\n\n" + e.Message;
                    C<TextBlock>("ProgressText").Text = "";
                    C<Button>("Action").Content = T("Назад", "Back");
                }
            } finally {
                busy = false;
                cancellation.Dispose();
                cancellation = null;
                CanCancel(true);
                Show("Action", true);
                C<Button>("Language").IsEnabled = !failed;
                if (!failed) Localize();
            }
        }
    }

    internal static class Program {
        [STAThread]
        static int Main(string[] args) {
            var pc = new Deployment { Russian = CultureInfo.CurrentUICulture.TwoLetterISOLanguageName == "ru" };
            try {
                var path = pc.Registered;
                bool installedCopy = !String.IsNullOrEmpty(path) && String.Equals(Deployment.Self,
                    Path.Combine(path, Deployment.Uninstaller), StringComparison.OrdinalIgnoreCase);
                if ((args.Length == 0 && installedCopy) || (args.Length == 1 && args[0] == "--uninstall")) {
                    if (!installedCopy) return 1;
                    // A separate confirmation window can remove the installed copy without a reboot.
                    var temp = Path.Combine(Path.GetTempPath(), "RAyugram-Remove-" + Guid.NewGuid().ToString("N") + ".exe");
                    File.Copy(Deployment.Self, temp);
                    Process.Start(new ProcessStartInfo(temp, "--remove-ui") { UseShellExecute = false, WorkingDirectory = Path.GetTempPath() });
                    return 0;
                }
                bool remove = args.Length == 1 && args[0] == "--remove-ui";
                if (args.Length > 0 && !remove) return 1;
                using (var single = new Mutex(true, @"Local\RAyugram.Setup." + Deployment.ProductId, out var created)) {
                    if (!created) {
                        MessageBox.Show(pc.T("Установщик уже открыт.", "Setup is already running."), "RAyugram");
                        return 1;
                    }
                    ServicePointManager.SecurityProtocol = SecurityProtocolType.Tls12;
                    var app = new Application();
                    return app.Run(new Wizard(pc, remove).Window);
                }
            } catch (Exception e) {
                MessageBox.Show(e.Message, "RAyugram Desktop", MessageBoxButton.OK, MessageBoxImage.Error);
                return 1;
            }
        }
    }
}
