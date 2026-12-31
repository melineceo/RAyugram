using System;
using System.Diagnostics;
using System.IO;
using System.Net;
using System.Net.Http;
using System.Runtime.InteropServices;
using System.Security.Cryptography;
using System.Security.Cryptography.X509Certificates;
using System.Threading;
using System.Threading.Tasks;
using Microsoft.Win32;

namespace RAyugram.Setup {
    internal static class Transfer {
        internal const string VC = "https://aka.ms/vc14/vc_redist.x64.exe";
        internal const string Edge = "https://go.microsoft.com/fwlink/p/?LinkId=2124703";
        const string EdgeKey = @"Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}";

        internal static bool WebView() {
            foreach (var key in new[] { @"HKEY_CURRENT_USER\SOFTWARE\", @"HKEY_LOCAL_MACHINE\SOFTWARE\WOW6432Node\" }) {
                if (Version.TryParse(Registry.GetValue(key + EdgeKey, "pv", null) as string, out var v)
                    && v.Major > 0) return true;
            }
            return false;
        }

        internal static bool VisualCpp() {
            foreach (var name in new[] { "vcruntime140.dll", "vcruntime140_1.dll", "msvcp140.dll" }) {
                var file = Path.Combine(Environment.SystemDirectory, name);
                if (!File.Exists(file)) return false;
                var info = FileVersionInfo.GetVersionInfo(file);
                if (info.FileMajorPart < 14 || (info.FileMajorPart == 14 && info.FileMinorPart < 44)) return false;
            }
            return true;
        }

        // Follow only HTTPS redirects. Requests do not carry cookies, credentials or referrers.
        internal static async Task Download(string url, string destination, long exactSize,
            Action<double> report, CancellationToken cancel) {
            using (var handler = new HttpClientHandler { AllowAutoRedirect = false, UseCookies = false })
            using (var http = new HttpClient(handler))
            using (var limit = CancellationTokenSource.CreateLinkedTokenSource(cancel)) {
                http.DefaultRequestHeaders.UserAgent.ParseAdd("RAyugram-Setup/" + Build.Version);
                http.Timeout = TimeSpan.FromSeconds(60);
                limit.CancelAfter(TimeSpan.FromMinutes(20));
                var token = limit.Token;
                var next = new Uri(url);
                for (int hop = 0; hop < 8; ++hop) {
                    if (next.Scheme != Uri.UriSchemeHttps || next.UserInfo.Length > 0)
                        throw new InvalidDataException("HTTPS required");
                    using (var response = await http.GetAsync(next, HttpCompletionOption.ResponseHeadersRead, token)) {
                        int status = (int)response.StatusCode;
                        if ((status == 301 || status == 302 || status == 303 || status == 307 || status == 308)
                            && response.Headers.Location != null) {
                            next = new Uri(next, response.Headers.Location);
                            continue;
                        }
                        response.EnsureSuccessStatusCode();
                        long size = response.Content.Headers.ContentLength ?? exactSize;
                        long maximum = exactSize > 0 ? exactSize : 128L * 1024 * 1024;
                        if (size > maximum || (exactSize > 0 && size != exactSize))
                            throw new InvalidDataException("Content-Length");
                        using (var input = await response.Content.ReadAsStreamAsync())
                        using (token.Register(() => input.Dispose()))
                        using (var output = new FileStream(destination, FileMode.CreateNew, FileAccess.Write, FileShare.None, 81920, true)) {
                            var buffer = new byte[81920];
                            long total = 0;
                            int read;
                            var interval = Stopwatch.StartNew();
                            while ((read = await input.ReadAsync(buffer, 0, buffer.Length, token)) != 0) {
                                total += read;
                                if (total > maximum) throw new InvalidDataException("Content-Length");
                                await output.WriteAsync(buffer, 0, read, token);
                                if (size > 0 && interval.ElapsedMilliseconds > 75) {
                                    report(Math.Min(1.0, total / (double)size));
                                    interval.Restart();
                                }
                            }
                            token.ThrowIfCancellationRequested();
                            if (total == 0 || (size > 0 && total != size)) throw new EndOfStreamException();
                            report(1);
                        }
                        return;
                    }
                }
                throw new HttpRequestException("Redirect limit");
            }
        }

        internal static void VerifyPackage(Stream file, long length, string expected) {
            if (length < 1 || file.Length != length) throw new InvalidDataException("Content-Length");
            using (var sha = SHA256.Create()) {
                string hash = BitConverter.ToString(sha.ComputeHash(file)).Replace("-", "");
                if (!String.Equals(hash, expected, StringComparison.OrdinalIgnoreCase))
                    throw new InvalidDataException("SHA-256");
            }
            file.Position = 0;
        }

        // Authenticode must verify the file content as well as the publisher.
        [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
        struct TrustFile {
            public uint size;
            public IntPtr path, handle, subject;
        }
        [StructLayout(LayoutKind.Sequential)]
        struct TrustData {
            public uint size;
            public IntPtr policy, client;
            public uint ui, revoke, choice;
            public IntPtr file;
            public uint action;
            public IntPtr state, url;
            public uint flags, context;
            public IntPtr signature;
        }
        [DllImport("wintrust.dll", ExactSpelling = true, PreserveSig = true)]
        static extern int WinVerifyTrust(IntPtr hwnd, ref Guid action, ref TrustData data);

        internal static void VerifyMicrosoft(string path) {
            var policy = new Guid("00AAC56B-CD44-11D0-8CC2-00C04FC295EE");
            var file = new TrustFile {
                size = (uint)Marshal.SizeOf(typeof(TrustFile)),
                path = Marshal.StringToCoTaskMemUni(path)
            };
            var data = new TrustData {
                size = (uint)Marshal.SizeOf(typeof(TrustData)),
                ui = 2, revoke = 1, choice = 1,
                file = Marshal.AllocCoTaskMem((int)file.size),
                flags = 0x80 // WTD_REVOCATION_CHECK_CHAIN_EXCLUDE_ROOT
            };
            try {
                Marshal.StructureToPtr(file, data.file, false);
                int code = WinVerifyTrust(new IntPtr(-1), ref policy, ref data);
                if (code != 0) throw new CryptographicException("Authenticode 0x" + code.ToString("X8"));
                using (var cert = new X509Certificate2(X509Certificate.CreateFromSignedFile(path))) {
                    if (cert.GetNameInfo(X509NameType.SimpleName, false) != "Microsoft Corporation")
                        throw new CryptographicException("Microsoft Corporation");
                }
            } finally {
                Marshal.FreeCoTaskMem(data.file);
                Marshal.FreeCoTaskMem(file.path);
            }
        }

        internal static bool RunDependency(string path, bool vc) {
            var info = new ProcessStartInfo(path, vc ? "/install /passive /norestart" : "/silent /install") {
                UseShellExecute = true,
                WorkingDirectory = Path.GetDirectoryName(path)
            };
            // Hold the verified file read-only until the child process exits.
            using (var protect = new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.Read)) {
                VerifyMicrosoft(path);
                using (var child = Process.Start(info)) {
                    child.WaitForExit();
                    if (child.ExitCode == 3010) return true;
                    if (!(vc ? VisualCpp() : WebView()))
                        throw new IOException((vc ? "Visual C++" : "WebView2") + " (0x" + child.ExitCode.ToString("X8") + ")");
                }
            }
            return false;
        }
    }
}
