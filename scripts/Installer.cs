using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.IO.Compression;
using System.Reflection;
using System.Threading;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Input;
using System.Windows.Markup;
using System.Windows.Media;
using System.Windows.Media.Effects;
using System.Windows.Media.Imaging;
using Microsoft.Win32;

[assembly: AssemblyTitle("CareyDesk v2.31 Setup")]
[assembly: AssemblyProduct("CareyDesk")]
[assembly: AssemblyVersion("2.3.1.0")]
[assembly: AssemblyFileVersion("2.3.1.0")]
[assembly: AssemblyInformationalVersion("2.31")]
[assembly: AssemblyCopyright("Based on Smooth by Szymon / fursonek, GPL-3.0-only")]

namespace CareyDeskInstaller
{
    public class Program
    {
        [STAThread]
        public static int Main(string[] args)
        {
            bool silent = args.Length == 1 && (args[0].Equals("/silent", StringComparison.OrdinalIgnoreCase) ||
                                              args[0].Equals("--silent", StringComparison.OrdinalIgnoreCase));
            if (args.Length != 0 && !silent) return 2;
            using (var gate = new Mutex(false, @"Local\CareyDesk.Setup"))
            {
                try { if (!gate.WaitOne(0)) return 3; }
                catch (AbandonedMutexException) { }
                try
                {
                    var setup = new Setup();
                    if (silent)
                    {
                        setup.Install(delegate { });
                        return 0;
                    }
                    return new Application().Run(new InstallerWindow(setup));
                }
                catch (Exception e)
                {
                    if (!silent) MessageBox.Show(e.Message, "CareyDesk", MessageBoxButton.OK, MessageBoxImage.Error);
                    return 1;
                }
                finally { gate.ReleaseMutex(); }
            }
        }
    }

    internal sealed class Setup
    {
        internal const string AppName = "CareyDesk";
        internal const string AppVersion = "2.31";
        private const string Publisher = "CareyDesk contributors";
        private const string UninstallKey = @"Software\Microsoft\Windows\CurrentVersion\Uninstall\CareyDesk";
        private const string RunKey = @"Software\Microsoft\Windows\CurrentVersion\Run";
        private static readonly string DesktopLink = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.DesktopDirectory), "CareyDesk.lnk");
        internal string Target;
        internal bool Existing, Desktop, AutoStart, Tools;
        private readonly bool DesktopWasPresent;
        internal bool Launch = true;
        private string Exe { get { return Path.Combine(Target, "CareyDesk.exe"); } }

        internal Setup()
        {
            using (var key = Registry.CurrentUser.OpenSubKey(UninstallKey))
            using (var run = Registry.CurrentUser.OpenSubKey(RunKey))
            {
                string registered = key == null ? null : key.GetValue("InstallLocation") as string;
                Target = String.IsNullOrWhiteSpace(registered)
                    ? Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "Programs", AppName)
                    : Path.GetFullPath(registered);
                Existing = File.Exists(Exe) || (!String.IsNullOrWhiteSpace(registered) &&
                    String.Equals(Path.GetFileName(Target), AppName, StringComparison.OrdinalIgnoreCase));
                DesktopWasPresent = Existing && File.Exists(DesktopLink);
                Desktop = !Existing || DesktopWasPresent;
                AutoStart = !Existing || (run != null && run.GetValue(AppName) != null);
                Tools = key == null || (key.GetValue("InstallTools") as string) != "0";
            }
        }

        private static void RunHelper(string exe, string arguments)
        {
            var info = new ProcessStartInfo(exe, arguments) {
                UseShellExecute = false, CreateNoWindow = true, WorkingDirectory = Path.GetTempPath()
            };
            using (var proc = Process.Start(info))
            {
                if (!proc.WaitForExit(60000) || proc.ExitCode != 0)
                    throw new IOException("CareyDesk 未能完成操作，请检查安装目录或退出正在运行的程序后重试。");
            }
        }

        private void CheckTarget()
        {
            if (!Path.IsPathRooted(Target) || String.IsNullOrEmpty(Path.GetFileName(Target)))
                throw new IOException("请选择专用的 CareyDesk 文件夹。");
            Target = Path.GetFullPath(Target);
            if (Existing && File.Exists(Exe) && FileVersionInfo.GetVersionInfo(Exe).ProductName != AppName)
                throw new IOException("无法确认已安装的 CareyDesk。");
            if (!Existing && !String.Equals(Path.GetFileName(Target), AppName, StringComparison.OrdinalIgnoreCase))
                Target = Path.Combine(Target, AppName);
            if (!Existing && Directory.Exists(Target) && Directory.GetFileSystemEntries(Target).Length != 0)
                throw new IOException("首次安装请选择空文件夹。");
            foreach (string dir in new[] { Target, Path.Combine(Target, "tools") })
                if (Directory.Exists(dir) && (File.GetAttributes(dir) & FileAttributes.ReparsePoint) != 0)
                    throw new IOException("安装目录不能为目录链接。");
        }

        // Extract before closing anything. Keep the old files until every replacement succeeds.
        private void Deploy(bool mainOnly, Action<int,string> progress)
        {
            CheckTarget();
            Directory.CreateDirectory(Target);
            string stage = Path.Combine(Target, ".setup-" + Guid.NewGuid().ToString("N"));
            Directory.CreateDirectory(stage);
            var backups = new Stack<KeyValuePair<string,string>>();
            bool keepBackup = false;
            try
            {
                progress(10, "正在解压安装文件");
                using (var stream = Assembly.GetExecutingAssembly().GetManifestResourceStream("CareyDeskPayload.zip"))
                using (var zip = new ZipArchive(stream, ZipArchiveMode.Read))
                    zip.ExtractToDirectory(stage);
                string helper = Path.Combine(stage, "CareyDesk.exe");
                if (Existing && File.Exists(Exe))
                {
                    progress(35, "正在退出已安装的 CareyDesk 和实用工具");
                    RunHelper(helper, "--prepare-upgrade \"" + Target + "\"");
                    // The taskbar watchdog may outlive the shell by a few seconds.
                    for (int i = 0; i < 100; i++)
                    {
                        try { using (File.Open(Exe, FileMode.Open, FileAccess.Write, FileShare.None)) { } break; }
                        catch (IOException) { if (i == 99) throw; }
                        catch (UnauthorizedAccessException) { if (i == 99) throw; }
                        Thread.Sleep(100);
                    }
                }
                progress(55, "正在写入程序文件");
                foreach (string src in Directory.GetFiles(stage, "*", SearchOption.AllDirectories))
                {
                    if (mainOnly && src != helper) continue;
                    string relative = src.Substring(stage.Length + 1);
                    if (!Tools && relative.StartsWith(@"tools\", StringComparison.OrdinalIgnoreCase)) continue;
                    string dest = Path.Combine(Target, relative);
                    Directory.CreateDirectory(Path.GetDirectoryName(dest));
                    string backup = null;
                    if (File.Exists(dest))
                    {
                        backup = Path.Combine(stage, Guid.NewGuid().ToString("N"));
                        File.Replace(src, dest, backup);
                    }
                    else File.Move(src, dest);
                    backups.Push(new KeyValuePair<string,string>(dest, backup));
                }
            }
            catch
            {
                foreach (var pair in backups)
                {
                    try
                    {
                        if (pair.Value == null) File.Delete(pair.Key);
                        else File.Replace(pair.Value, pair.Key, null);
                    }
                    catch { keepBackup = true; }
                }
                if (keepBackup) throw new IOException("部分文件未能还原，备份保存在 " + stage);
                throw;
            }
            finally { if (!keepBackup) Directory.Delete(stage, true); }
        }

        internal void Uninstall(bool clean, Action<int,string> progress)
        {
            CheckTarget();
            if (!Existing) throw new IOException("未找到已安装的 CareyDesk。");
            // v1 only accepted --uninstall. Put the new, path-checked uninstaller in its place.
            if (!File.Exists(Exe) || FileVersionInfo.GetVersionInfo(Exe).FileMajorPart < 2) Deploy(true, progress);
            progress(70, "正在还原任务栏、看图器和快捷方式");
            RunHelper(Exe, clean ? "--uninstall-clean" : "--uninstall-now");
            for (int i = 0; i < 125 && File.Exists(Exe); i++) Thread.Sleep(250);
            if (File.Exists(Exe)) throw new IOException("安装文件仍在使用中，请退出 CareyDesk 后重试。");
        }

        internal void Install(Action<int,string> progress)
        {
            Deploy(false, progress);
            Existing = true;
            progress(76, "正在配置开始菜单与开机自启");
            string icon = Path.Combine(Target, "careydesk.ico");
            string menu = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.Programs), AppName);
            Directory.CreateDirectory(menu);
            CreateShortcut(Path.Combine(menu, "CareyDesk.lnk"), Exe, "", Target, icon, AppName);
            CreateShortcut(Path.Combine(menu, "恢复 Windows 原生任务栏.lnk"), Exe, "--restore", Target, icon, "恢复 Windows 原生任务栏");
            CreateShortcut(Path.Combine(menu, "卸载 CareyDesk.lnk"), Exe, "--uninstall", Target, icon, "卸载 CareyDesk");
            if (Desktop) CreateShortcut(DesktopLink, Exe, "", Target, icon, AppName);
            else if (DesktopWasPresent) File.Delete(DesktopLink);
            using (var run = Registry.CurrentUser.CreateSubKey(RunKey))
            {
                if (AutoStart) run.SetValue(AppName, "\"" + Exe + "\"");
                else run.DeleteValue(AppName, false);
            }
            using (var key = Registry.CurrentUser.CreateSubKey(UninstallKey))
            {
                key.SetValue("DisplayName", AppName);
                key.SetValue("DisplayVersion", AppVersion);
                key.SetValue("Publisher", Publisher);
                key.SetValue("InstallLocation", Target);
                key.SetValue("InstallTools", Tools ? "1" : "0");
                key.SetValue("DisplayIcon", icon);
                key.SetValue("UninstallString", "\"" + Exe + "\" --uninstall");
                key.SetValue("NoModify", 1, RegistryValueKind.DWord);
                key.SetValue("NoRepair", 1, RegistryValueKind.DWord);
            }
            progress(92, "正在应用看图器偏好");
            if (Tools) RunHelper(Exe, "--sync-photo");
            if (Launch) Process.Start(new ProcessStartInfo(Exe, "--background") { WorkingDirectory = Target, UseShellExecute = false });
        }

        private static void CreateShortcut(string lnkPath, string targetPath, string args, string workDir, string iconPath, string desc)
        {
            var shellType = Type.GetTypeFromProgID("WScript.Shell");
            dynamic shell = Activator.CreateInstance(shellType);
            dynamic shortcut = shell.CreateShortcut(lnkPath);
            shortcut.TargetPath = targetPath;
            shortcut.Arguments = args;
            shortcut.WorkingDirectory = workDir;
            shortcut.IconLocation = iconPath + ",0";
            shortcut.Description = desc;
            shortcut.Save();
        }

    }

    internal sealed class InstallerWindow : Window
    {
        private const string AppName = Setup.AppName;
        private const string AppVersion = Setup.AppVersion;
        private const string EditionTag = "当前用户安装";
        private readonly Setup _setup;
        private ToggleButton _tglTools;
        private CheckBox _clean;
        private TextBox _txtPath;
        private ToggleButton _tglDesktopShortcut;
        private ToggleButton _tglAutoStart;
        private ToggleButton _tglLaunchAfter;
        private Border _progressTrack;
        private Border _progressFill;
        private TextBlock _txtStatus;
        private TextBlock _txtPercent;
        private Border _btnMain;
        private TextBlock _txtBtnMain;
        private bool _installing = false;

        // Apple / CareyClash light frosted aesthetic palette
        private static readonly Color ColBg = Color.FromRgb(242, 245, 251);
        private static readonly Color ColCard = Color.FromRgb(255, 255, 255);
        private static readonly Color ColText = Color.FromRgb(23, 27, 38);
        private static readonly Color ColSub = Color.FromRgb(118, 128, 146);
        private static readonly Color ColBlue = Color.FromRgb(0, 122, 255);
        private static readonly Color ColEmerald = Color.FromRgb(16, 185, 129);
        private static readonly Color ColDivider = Color.FromRgb(235, 238, 245);

        public InstallerWindow(Setup setup)
        {
            _setup = setup;
            Closing += delegate(object sender, System.ComponentModel.CancelEventArgs e) { e.Cancel = _installing; };
            Title = "CareyDesk v" + AppVersion + " 安装程序";
            Width = 504;
            SizeToContent = SizeToContent.Height;
            WindowStyle = WindowStyle.None;
            AllowsTransparency = true;
            Background = Brushes.Transparent;
            WindowStartupLocation = WindowStartupLocation.CenterScreen;
            ResizeMode = ResizeMode.NoResize;
            FontFamily = new FontFamily("Microsoft YaHei UI, Segoe UI");

            BuildUi();
        }

        private void BuildUi()
        {
            var outer = new Grid { Margin = new Thickness(14) };
            Content = new Viewbox { Child = outer, StretchDirection = StretchDirection.DownOnly, MaxHeight = SystemParameters.WorkArea.Height };
            outer.Width = Width;

            var shell = new Border
            {
                CornerRadius = new CornerRadius(24),
                Background = new SolidColorBrush(ColBg),
                BorderBrush = new SolidColorBrush(Color.FromArgb(40, 15, 23, 42)),
                BorderThickness = new Thickness(1),
                Effect = new DropShadowEffect { Color = Color.FromRgb(15, 23, 42), BlurRadius = 28, ShadowDepth = 6, Opacity = 0.22 }
            };
            outer.Children.Add(shell);

            var root = new Grid();
            shell.Child = root;

            // Apple-style subtle radial aura at top (matches CareyClash installer)
            root.Children.Add(new Border
            {
                CornerRadius = new CornerRadius(24, 24, 0, 0),
                IsHitTestVisible = false,
                Background = new RadialGradientBrush
                {
                    Center = new Point(0.5, 0.12),
                    GradientOrigin = new Point(0.5, 0.12),
                    RadiusX = 0.9,
                    RadiusY = 0.55,
                    GradientStops = new GradientStopCollection
                    {
                        new GradientStop(Color.FromArgb(52, 99, 102, 241), 0.0),
                        new GradientStop(Color.FromArgb(26, 56, 189, 248), 0.45),
                        new GradientStop(Color.FromArgb(0, 242, 245, 251), 1.0)
                    }
                }
            });

            var mainStack = new StackPanel { Margin = new Thickness(24, 16, 24, 22) };
            root.Children.Add(mainStack);

            // Draggable top bar: version pill on left, circular minimize & close buttons on right
            var topBar = new Grid { Height = 30, Background = Brushes.Transparent };
            topBar.MouseLeftButtonDown += delegate(object s, MouseButtonEventArgs e)
            {
                if (e.ButtonState == MouseButtonState.Pressed) DragMove();
            };

            var verPill = new Border
            {
                Background = new SolidColorBrush(Color.FromArgb(24, 0, 122, 255)),
                CornerRadius = new CornerRadius(10),
                Padding = new Thickness(10, 3, 10, 3),
                HorizontalAlignment = HorizontalAlignment.Left,
                VerticalAlignment = VerticalAlignment.Center,
                Child = new TextBlock
                {
                    Text = "v" + AppVersion + " · " + EditionTag,
                    FontSize = 11,
                    FontWeight = FontWeights.SemiBold,
                    Foreground = new SolidColorBrush(ColBlue)
                }
            };
            topBar.Children.Add(verPill);

            var winBtns = new StackPanel
            {
                Orientation = Orientation.Horizontal,
                HorizontalAlignment = HorizontalAlignment.Right,
                VerticalAlignment = VerticalAlignment.Center
            };
            var btnMin = new Border
            {
                Width = 28,
                Height = 28,
                CornerRadius = new CornerRadius(14),
                Background = new SolidColorBrush(Color.FromArgb(14, 15, 23, 42)),
                Margin = new Thickness(0, 0, 6, 0),
                Cursor = Cursors.Hand,
                ToolTip = "最小化",
                Child = new TextBlock
                {
                    Text = "—",
                    FontSize = 10.5,
                    FontWeight = FontWeights.Bold,
                    Foreground = new SolidColorBrush(ColSub),
                    HorizontalAlignment = HorizontalAlignment.Center,
                    VerticalAlignment = VerticalAlignment.Center
                }
            };
            btnMin.PreviewMouseLeftButtonDown += delegate(object s, MouseButtonEventArgs e) { e.Handled = true; WindowState = WindowState.Minimized; };

            var btnClose = new Border
            {
                Width = 28,
                Height = 28,
                CornerRadius = new CornerRadius(14),
                Background = new SolidColorBrush(Color.FromArgb(14, 15, 23, 42)),
                Cursor = Cursors.Hand,
                ToolTip = "关闭",
                Child = new TextBlock
                {
                    Text = "✕",
                    FontSize = 11.5,
                    FontWeight = FontWeights.SemiBold,
                    Foreground = new SolidColorBrush(ColSub),
                    HorizontalAlignment = HorizontalAlignment.Center,
                    VerticalAlignment = VerticalAlignment.Center
                }
            };
            btnClose.PreviewMouseLeftButtonDown += delegate(object s, MouseButtonEventArgs e) { e.Handled = true; if (!_installing) Close(); };

            winBtns.Children.Add(btnMin);
            winBtns.Children.Add(btnClose);
            topBar.Children.Add(winBtns);
            mainStack.Children.Add(topBar);

            // Hero Icon + Title (loads embedded careydesk.ico / careydock_crown.ico from payload)
            ImageSource embeddedIcon = LoadEmbeddedAppIcon();
            if (embeddedIcon != null)
            {
                var heroImg = new Image
                {
                    Source = embeddedIcon,
                    Width = 76,
                    Height = 76,
                    HorizontalAlignment = HorizontalAlignment.Center,
                    Margin = new Thickness(0, 8, 0, 10),
                    Effect = new DropShadowEffect { Color = Color.FromRgb(79, 70, 229), BlurRadius = 22, ShadowDepth = 4, Opacity = 0.22 }
                };
                RenderOptions.SetBitmapScalingMode(heroImg, BitmapScalingMode.HighQuality);
                mainStack.Children.Add(heroImg);
            }
            else
            {
                var iconSquircle = new Border
                {
                    Width = 72,
                    Height = 72,
                    CornerRadius = new CornerRadius(18),
                    HorizontalAlignment = HorizontalAlignment.Center,
                    Margin = new Thickness(0, 10, 0, 12),
                    Background = new LinearGradientBrush
                    {
                        StartPoint = new Point(0, 0),
                        EndPoint = new Point(1, 1),
                        GradientStops = new GradientStopCollection
                        {
                            new GradientStop(Color.FromRgb(236, 241, 248), 0.0),
                            new GradientStop(Color.FromRgb(203, 213, 225), 1.0)
                        }
                    },
                    BorderBrush = new SolidColorBrush(Color.FromArgb(180, 255, 255, 255)),
                    BorderThickness = new Thickness(1.5),
                    Effect = new DropShadowEffect { Color = Color.FromRgb(79, 70, 229), BlurRadius = 22, ShadowDepth = 4, Opacity = 0.22 },
                    Child = new TextBlock
                    {
                        Text = "D",
                        FontFamily = new FontFamily("Segoe UI, Microsoft YaHei UI"),
                        FontSize = 38,
                        FontWeight = FontWeights.Bold,
                        HorizontalAlignment = HorizontalAlignment.Center,
                        VerticalAlignment = VerticalAlignment.Center,
                        Foreground = new SolidColorBrush(ColBlue)
                    }
                };
                mainStack.Children.Add(iconSquircle);
            }

            mainStack.Children.Add(new TextBlock
            {
                Text = "CareyDesk",
                FontSize = 24,
                FontWeight = FontWeights.Bold,
                Foreground = new SolidColorBrush(ColText),
                HorizontalAlignment = HorizontalAlignment.Center
            });
            mainStack.Children.Add(new TextBlock
            {
                Text = "Windows 11 悬浮毛玻璃桌面壳 · 分类栏与 Carey 系列工作台",
                FontSize = 12,
                Foreground = new SolidColorBrush(ColSub),
                HorizontalAlignment = HorizontalAlignment.Center,
                Margin = new Thickness(0, 4, 0, 18)
            });

            // Install Path Card
            var pathCard = CreateCard();
            pathCard.Padding = new Thickness(14, 12, 14, 12);
            pathCard.Margin = new Thickness(0, 0, 0, 12);
            var pathStack = new StackPanel();
            pathCard.Child = pathStack;
            pathStack.Children.Add(new TextBlock
            {
                Text = "安装位置（自动升级旧版并保留个人配置）",
                FontSize = 11.5,
                FontWeight = FontWeights.SemiBold,
                Foreground = new SolidColorBrush(ColSub),
                Margin = new Thickness(0, 0, 0, 6)
            });

            var pathRow = new Grid();
            pathRow.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
            pathRow.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(8) });
            pathRow.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
            pathStack.Children.Add(pathRow);

            _txtPath = new TextBox
            {
                Text = _setup.Target,
                IsReadOnly = _setup.Existing,
                Height = 32,
                FontSize = 12,
                Padding = new Thickness(8, 5, 8, 5),
                Background = new SolidColorBrush(ColBg),
                Foreground = new SolidColorBrush(ColText),
                BorderBrush = new SolidColorBrush(ColDivider),
                BorderThickness = new Thickness(1)
            };
            Grid.SetColumn(_txtPath, 0);
            pathRow.Children.Add(_txtPath);

            var btnBrowse = new Border
            {
                Background = new SolidColorBrush(ColBg),
                CornerRadius = new CornerRadius(10),
                Padding = new Thickness(12, 6, 12, 6),
                Cursor = Cursors.Hand,
                VerticalAlignment = VerticalAlignment.Center,
                Child = new TextBlock { Text = "更改", FontSize = 12, FontWeight = FontWeights.SemiBold, Foreground = new SolidColorBrush(ColBlue) }
            };
            btnBrowse.MouseLeftButtonUp += delegate
            {
                if (_installing) return;
                using (var fbd = new System.Windows.Forms.FolderBrowserDialog())
                {
                    fbd.Description = "选择 CareyDesk 安装目录";
                    fbd.SelectedPath = _txtPath.Text;
                    if (fbd.ShowDialog() == System.Windows.Forms.DialogResult.OK)
                    {
                        string sel = fbd.SelectedPath;
                        if (!String.Equals(Path.GetFileName(sel), AppName, StringComparison.OrdinalIgnoreCase))
                            sel = Path.Combine(sel, AppName);
                        _txtPath.Text = sel;
                    }
                }
            };
            if (_setup.Existing) btnBrowse.Visibility = Visibility.Collapsed;
            Grid.SetColumn(btnBrowse, 2);
            pathRow.Children.Add(btnBrowse);
            mainStack.Children.Add(pathCard);

            // Options Card with iOS green toggle switches
            var optCard = CreateCard();
            optCard.Margin = new Thickness(0, 0, 0, 16);
            var optStack = new StackPanel();
            optCard.Child = optStack;

            Style tglStyle = CreateIosToggleStyle();
            _tglDesktopShortcut = new ToggleButton { Style = tglStyle, IsChecked = _setup.Desktop, VerticalAlignment = VerticalAlignment.Center };
            _tglAutoStart = new ToggleButton { Style = tglStyle, IsChecked = _setup.AutoStart, VerticalAlignment = VerticalAlignment.Center };
            _tglLaunchAfter = new ToggleButton { Style = tglStyle, IsChecked = true, VerticalAlignment = VerticalAlignment.Center };

            _tglTools = new ToggleButton { Style = tglStyle, IsChecked = _setup.Tools, VerticalAlignment = VerticalAlignment.Center };
            _tglTools.IsEnabled = !(_setup.Existing && Directory.Exists(Path.Combine(_setup.Target, "tools")) && _setup.Tools);
            optStack.Children.Add(CreateOptionRow("安装实用工具箱\n文件管理器 / 任务管理器 / 秒开看图器 / 磁盘分析与清理", _tglTools, true));
            optStack.Children.Add(CreateOptionRow("创建桌面快捷方式（CareyDesk）", _tglDesktopShortcut, true));
            optStack.Children.Add(CreateOptionRow("开机自动启动 CareyDesk 毛玻璃桌面栏", _tglAutoStart, true));
            optStack.Children.Add(CreateOptionRow("安装完成后自动启动（退出即恢复原生任务栏）", _tglLaunchAfter, false));
            mainStack.Children.Add(optCard);

            // Progress Area
            var progHdr = new Grid { Margin = new Thickness(2, 0, 2, 6) };
            _txtStatus = new TextBlock
            {
                Text = _setup.Existing ? "已检测到 CareyDesk，升级将保留个人配置" : "准备就绪，点击下方按钮一键安装",
                FontSize = 11.5,
                Foreground = new SolidColorBrush(ColSub),
                VerticalAlignment = VerticalAlignment.Center,
                TextTrimming = TextTrimming.CharacterEllipsis
            };
            _txtPercent = new TextBlock
            {
                Text = "0%",
                FontSize = 11.5,
                FontWeight = FontWeights.SemiBold,
                Foreground = new SolidColorBrush(ColBlue),
                HorizontalAlignment = HorizontalAlignment.Right
            };
            progHdr.Children.Add(_txtStatus);
            progHdr.Children.Add(_txtPercent);
            mainStack.Children.Add(progHdr);

            _progressTrack = new Border
            {
                Height = 7,
                CornerRadius = new CornerRadius(3.5),
                Background = new SolidColorBrush(Color.FromRgb(226, 232, 240)),
                Margin = new Thickness(0, 0, 0, 18)
            };
            _progressFill = new Border
            {
                Width = 0,
                HorizontalAlignment = HorizontalAlignment.Left,
                CornerRadius = new CornerRadius(3.5),
                Background = new LinearGradientBrush(ColBlue, ColEmerald, 0)
            };
            _progressTrack.Child = _progressFill;
            mainStack.Children.Add(_progressTrack);

            // Primary Action Button
            _txtBtnMain = new TextBlock
            {
                Text = _setup.Existing ? "升级 / 修复" : "一键安装 CareyDesk v" + AppVersion,
                FontSize = 14,
                FontWeight = FontWeights.Bold,
                Foreground = Brushes.White,
                HorizontalAlignment = HorizontalAlignment.Center
            };
            _btnMain = new Border
            {
                Background = new SolidColorBrush(ColBlue),
                CornerRadius = new CornerRadius(14),
                Padding = new Thickness(0, 12, 0, 12),
                Cursor = Cursors.Hand,
                Effect = new DropShadowEffect { Color = ColBlue, BlurRadius = 16, ShadowDepth = 3, Opacity = 0.28 },
                Child = _txtBtnMain
            };
            _btnMain.MouseLeftButtonUp += delegate { Begin(false); };
            mainStack.Children.Add(_btnMain);
            if (_setup.Existing)
            {
                var remove = new Button
                {
                    Content = "一键卸载并还原", FontSize = 14, Height = 40,
                    Foreground = Brushes.Firebrick, Background = Brushes.White,
                    Margin = new Thickness(0, 10, 0, 10)
                };
                remove.Click += delegate { Begin(true); };
                mainStack.Children.Add(remove);
                _clean = new CheckBox { Content = "同时清除个人配置与待办", IsChecked = false, HorizontalAlignment = HorizontalAlignment.Center };
                mainStack.Children.Add(_clean);
            }
        }

        private void Begin(bool uninstall)
        {
            if (_installing) return;
            bool clean = uninstall && _clean.IsChecked == true;
            if (uninstall && MessageBox.Show(clean ? "确认卸载并清除个人配置、待办和剪贴板记录？" : "确认卸载并还原系统设置？个人数据将保留。",
                    "CareyDesk", MessageBoxButton.YesNo, MessageBoxImage.Question, MessageBoxResult.No) != MessageBoxResult.Yes) return;
            if (!_setup.Existing) _setup.Target = _txtPath.Text.Trim();
            _setup.Desktop = _tglDesktopShortcut.IsChecked == true;
            _setup.AutoStart = _tglAutoStart.IsChecked == true;
            _setup.Launch = _tglLaunchAfter.IsChecked == true;
            _setup.Tools = _tglTools.IsChecked == true;
            _installing = true;
            IsEnabled = false;
            _txtBtnMain.Text = uninstall ? "正在卸载" : "正在安装";
            ThreadPool.QueueUserWorkItem(delegate
            {
                try
                {
                    if (uninstall) _setup.Uninstall(clean, SetProgress);
                    else _setup.Install(SetProgress);
                    SetProgress(100, uninstall ? "已卸载并还原" : "安装完成");
                    Dispatcher.Invoke(new Action(delegate { _installing = false; Close(); }));
                }
                catch (Exception ex)
                {
                    Dispatcher.Invoke(new Action(delegate
                    {
                        _installing = false;
                        IsEnabled = true;
                        _txtBtnMain.Text = _setup.Existing ? "升级 / 修复" : "重试安装";
                        SetProgress(0, "操作未完成");
                        MessageBox.Show(ex.Message, "CareyDesk", MessageBoxButton.OK, MessageBoxImage.Error);
                    }));
                }
            });
        }

        private void SetProgress(int pct, string msg)
        {
            Dispatcher.Invoke(new Action(delegate
            {
                _txtStatus.Text = msg;
                _txtPercent.Text = pct + "%";
                double maxW = _progressTrack.ActualWidth > 10 ? _progressTrack.ActualWidth : 392;
                _progressFill.Width = maxW * (pct / 100.0);
            }));
        }

        private static ImageSource LoadEmbeddedAppIcon()
        {
            try
            {
                using (Stream s = Assembly.GetExecutingAssembly().GetManifestResourceStream("CareyDeskPayload.zip"))
                {
                    if (s == null) return null;
                    using (var archive = new ZipArchive(s, ZipArchiveMode.Read))
                    {
                        foreach (var preferred in new[] { "careydock_crown.ico", "careydesk.ico" })
                        {
                            foreach (var entry in archive.Entries)
                            {
                                string norm = entry.FullName.Replace('\\', '/').TrimStart('/');
                                if (string.Equals(norm, preferred, StringComparison.OrdinalIgnoreCase))
                                {
                                    using (var es = entry.Open())
                                    using (var ms = new MemoryStream())
                                    {
                                        es.CopyTo(ms);
                                        ms.Position = 0;
                                        var dec = new IconBitmapDecoder(ms, BitmapCreateOptions.PreservePixelFormat, BitmapCacheOption.OnLoad);
                                        BitmapFrame best = null;
                                        foreach (var fr in dec.Frames)
                                        {
                                            if (best == null || fr.PixelWidth > best.PixelWidth) best = fr;
                                        }
                                        if (best != null) { best.Freeze(); return best; }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            catch { }
            return null;
        }

        private static Border CreateCard()
        {
            return new Border
            {
                Background = new SolidColorBrush(ColCard),
                CornerRadius = new CornerRadius(16),
                Effect = new DropShadowEffect { Color = Color.FromRgb(15, 23, 42), BlurRadius = 16, ShadowDepth = 2, Opacity = 0.06 }
            };
        }

        private static Grid CreateOptionRow(string title, ToggleButton tgl, bool divider)
        {
            var g = new Grid { Height = 44 };
            var inner = new Grid { Margin = new Thickness(14, 0, 14, 0) };
            inner.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
            inner.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
            g.Children.Add(inner);

            var lbl = new TextBlock { Text = title, FontSize = 12.2, Foreground = new SolidColorBrush(ColText), VerticalAlignment = VerticalAlignment.Center };
            Grid.SetColumn(lbl, 0);
            Grid.SetColumn(tgl, 1);
            inner.Children.Add(lbl);
            inner.Children.Add(tgl);

            if (divider)
                g.Children.Add(new Border { Height = 1, Background = new SolidColorBrush(ColDivider), VerticalAlignment = VerticalAlignment.Bottom, Margin = new Thickness(14, 0, 0, 0) });
            return g;
        }

        private static Style CreateIosToggleStyle()
        {
            string xaml =
                "<Style xmlns='http://schemas.microsoft.com/winfx/2006/xaml/presentation' " +
                "xmlns:x='http://schemas.microsoft.com/winfx/2006/xaml' TargetType='ToggleButton'>" +
                "<Setter Property='Width' Value='42'/><Setter Property='Height' Value='24'/><Setter Property='Cursor' Value='Hand'/>" +
                "<Setter Property='Template'><Setter.Value><ControlTemplate TargetType='ToggleButton'>" +
                "<Border x:Name='Track' CornerRadius='12' Background='#E2E8F0'>" +
                "<Ellipse x:Name='Thumb' Width='20' Height='20' Fill='White' HorizontalAlignment='Left' Margin='2,0,0,0'>" +
                "<Ellipse.Effect><DropShadowEffect BlurRadius='4' ShadowDepth='1' Opacity='0.18'/></Ellipse.Effect></Ellipse></Border>" +
                "<ControlTemplate.Triggers><Trigger Property='IsChecked' Value='True'>" +
                "<Setter TargetName='Track' Property='Background' Value='#34C759'/>" +
                "<Setter TargetName='Thumb' Property='HorizontalAlignment' Value='Right'/>" +
                "<Setter TargetName='Thumb' Property='Margin' Value='0,0,2,0'/></Trigger></ControlTemplate.Triggers>" +
                "</ControlTemplate></Setter.Value></Setter></Style>";
            return (Style)XamlReader.Parse(xaml);
        }
    }
}
