using System;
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

[assembly: AssemblyTitle("CareyDesk v1.01 Fusion Test Setup")]
[assembly: AssemblyProduct("CareyDesk")]
[assembly: AssemblyVersion("1.0.1.0")]
[assembly: AssemblyFileVersion("1.0.1.0")]
[assembly: AssemblyInformationalVersion("1.01")]
[assembly: AssemblyCopyright("Based on Smooth by Szymon / fursonek, GPL-3.0-only")]

namespace CareyDeskInstaller
{
    public class Program
    {
        [STAThread]
        public static void Main(string[] args)
        {
            var app = new Application();
            app.Run(new InstallerWindow());
        }
    }

    public class InstallerWindow : Window
    {
        private const string AppName = "CareyDesk";
        private const string AppVersion = "1.01";
        private const string EditionTag = "融合测试版";
        private const string Publisher = "CareyDesk contributors";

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
        private bool _installed = false;
        private string _installedExePath = "";

        // Apple / CareyClash light frosted aesthetic palette
        private static readonly Color ColBg = Color.FromRgb(242, 245, 251);
        private static readonly Color ColCard = Color.FromRgb(255, 255, 255);
        private static readonly Color ColText = Color.FromRgb(23, 27, 38);
        private static readonly Color ColSub = Color.FromRgb(118, 128, 146);
        private static readonly Color ColBlue = Color.FromRgb(0, 122, 255);
        private static readonly Color ColEmerald = Color.FromRgb(16, 185, 129);
        private static readonly Color ColDivider = Color.FromRgb(235, 238, 245);

        public InstallerWindow()
        {
            Title = "CareyDesk v" + AppVersion + " 安装程序";
            Width = 468;
            MinHeight = 610;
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
            Content = outer;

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

            string defaultDir = Path.Combine(
                Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),
                "Programs",
                AppName
            );
            _txtPath = new TextBox
            {
                Text = defaultDir,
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
                        if (!sel.EndsWith(AppName, StringComparison.OrdinalIgnoreCase))
                            sel = Path.Combine(sel, AppName);
                        _txtPath.Text = sel;
                    }
                }
            };
            Grid.SetColumn(btnBrowse, 2);
            pathRow.Children.Add(btnBrowse);
            mainStack.Children.Add(pathCard);

            // Options Card with iOS green toggle switches
            var optCard = CreateCard();
            optCard.Margin = new Thickness(0, 0, 0, 16);
            var optStack = new StackPanel();
            optCard.Child = optStack;

            Style tglStyle = CreateIosToggleStyle();
            _tglDesktopShortcut = new ToggleButton { Style = tglStyle, IsChecked = true, VerticalAlignment = VerticalAlignment.Center };
            _tglAutoStart = new ToggleButton { Style = tglStyle, IsChecked = true, VerticalAlignment = VerticalAlignment.Center };
            _tglLaunchAfter = new ToggleButton { Style = tglStyle, IsChecked = true, VerticalAlignment = VerticalAlignment.Center };

            optStack.Children.Add(CreateOptionRow("创建桌面快捷方式（CareyDesk）", _tglDesktopShortcut, true));
            optStack.Children.Add(CreateOptionRow("开机自动启动 CareyDesk 毛玻璃桌面栏", _tglAutoStart, true));
            optStack.Children.Add(CreateOptionRow("安装完成后自动启动（退出即恢复原生任务栏）", _tglLaunchAfter, false));
            mainStack.Children.Add(optCard);

            // Progress Area
            var progHdr = new Grid { Margin = new Thickness(2, 0, 2, 6) };
            _txtStatus = new TextBlock
            {
                Text = "准备就绪，点击下方按钮一键安装",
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
                Text = "一键安装 CareyDesk v" + AppVersion,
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
            _btnMain.MouseLeftButtonUp += delegate { OnPrimaryButtonClicked(); };
            mainStack.Children.Add(_btnMain);
        }

        private void OnPrimaryButtonClicked()
        {
            if (_installing) return;
            if (_installed)
            {
                LaunchInstalled();
                Close();
                return;
            }

            string targetDir = (_txtPath.Text ?? "").Trim();
            if (string.IsNullOrEmpty(targetDir))
            {
                MessageBox.Show("请选择有效的安装目录。", "CareyDesk 安装程序", MessageBoxButton.OK, MessageBoxImage.Warning);
                return;
            }

            bool makeDesktop = _tglDesktopShortcut.IsChecked == true;
            bool enableStartup = _tglAutoStart.IsChecked == true;
            bool autoLaunch = _tglLaunchAfter.IsChecked == true;

            _installing = true;
            _txtBtnMain.Text = "正在安装...";
            _btnMain.Opacity = 0.78;
            _txtPath.IsEnabled = false;

            ThreadPool.QueueUserWorkItem(delegate
            {
                try
                {
                    SetProgress(15, "正在平滑停止旧版 CareyDesk 进程...");
                    // Ask only the installed CareyDesk to exit. Its data lives outside this folder.
                    string installed = Path.GetFullPath(Path.Combine(targetDir, "CareyDesk.exe"));
                    foreach (var proc in Process.GetProcessesByName(AppName))
                    {
                        using (proc)
                        {
                            string image;
                            try { image = proc.MainModule.FileName; }
                            catch (InvalidOperationException) { continue; }
                            catch (System.ComponentModel.Win32Exception) { continue; }
                            if (!string.Equals(image, installed, StringComparison.OrdinalIgnoreCase)) continue;
                            var quit = new ProcessStartInfo(installed, "--quit") { UseShellExecute = false, CreateNoWindow = true };
                            using (var request = Process.Start(quit))
                            {
                                if (!request.WaitForExit(12000) || !proc.WaitForExit(3000))
                                    throw new IOException("请退出正在运行的 CareyDesk 后重试。");
                            }
                            break;
                        }
                    }

                    SetProgress(42, "正在写入原生 Rust CareyDesk 核心程序...");
                    Directory.CreateDirectory(targetDir);

                    var asm = Assembly.GetExecutingAssembly();
                    using (var stream = asm.GetManifestResourceStream("CareyDeskPayload.zip"))
                    {
                        if (stream == null) throw new InvalidOperationException("安装包内缺少 CareyDeskPayload.zip 资源。");
                        using (var archive = new ZipArchive(stream, ZipArchiveMode.Read))
                        {
                            foreach (var entry in archive.Entries)
                            {
                                var destPath = Path.Combine(targetDir, entry.FullName.Replace('/', '\\'));
                                if (string.IsNullOrEmpty(entry.Name))
                                {
                                    Directory.CreateDirectory(destPath);
                                }
                                else
                                {
                                    var parent = Path.GetDirectoryName(destPath);
                                    if (!string.IsNullOrEmpty(parent)) Directory.CreateDirectory(parent);
                                    entry.ExtractToFile(destPath, true);
                                }
                            }
                        }
                    }

                    string exePath = Path.Combine(targetDir, "CareyDesk.exe");
                    string iconPath = Path.Combine(targetDir, "careydesk.ico");
                    if (!File.Exists(iconPath)) iconPath = exePath;

                    SetProgress(76, "正在配置开始菜单、快捷方式与开机自启...");
                    var startMenuDir = Path.Combine(
                        Environment.GetFolderPath(Environment.SpecialFolder.Programs),
                        AppName
                    );
                    Directory.CreateDirectory(startMenuDir);
                    CreateShortcut(Path.Combine(startMenuDir, "CareyDesk.lnk"), exePath, "", targetDir, iconPath, "CareyDesk 原生毛玻璃桌面壳");
                    CreateShortcut(Path.Combine(startMenuDir, "恢复 Windows 原生任务栏.lnk"), exePath, "--restore", targetDir, iconPath, "立即恢复 Windows 原生任务栏");
                    CreateShortcut(Path.Combine(startMenuDir, "卸载 CareyDesk.lnk"), exePath, "--uninstall", targetDir, iconPath, "卸载 CareyDesk");

                    if (makeDesktop)
                    {
                        var desktopDir = Environment.GetFolderPath(Environment.SpecialFolder.DesktopDirectory);
                        CreateShortcut(Path.Combine(desktopDir, "CareyDesk.lnk"), exePath, "", targetDir, iconPath, "CareyDesk 原生毛玻璃桌面壳");
                    }

                    using (var runKey = Registry.CurrentUser.OpenSubKey(@"Software\Microsoft\Windows\CurrentVersion\Run", true))
                    {
                        if (runKey != null)
                        {
                            if (enableStartup) runKey.SetValue(AppName, "\"" + exePath + "\"");
                            else runKey.DeleteValue(AppName, false);
                        }
                    }

                    using (var unKey = Registry.CurrentUser.CreateSubKey(@"Software\Microsoft\Windows\CurrentVersion\Uninstall\" + AppName))
                    {
                        if (unKey != null)
                        {
                            unKey.SetValue("DisplayName", AppName + " v" + AppVersion);
                            unKey.SetValue("DisplayVersion", AppVersion);
                            unKey.SetValue("Publisher", Publisher);
                            unKey.SetValue("InstallLocation", targetDir);
                            unKey.SetValue("DisplayIcon", iconPath);
                            unKey.SetValue("UninstallString", "\"" + exePath + "\" --uninstall");
                            unKey.SetValue("NoModify", 1, RegistryValueKind.DWord);
                            unKey.SetValue("NoRepair", 1, RegistryValueKind.DWord);
                        }
                    }

                    _installedExePath = exePath;
                    _installed = true;
                    _installing = false;
                    SetProgress(100, "安装完成！CareyDesk v" + AppVersion + " 已准备就绪");

                    Dispatcher.Invoke(new Action(delegate
                    {
                        _btnMain.Background = new SolidColorBrush(ColEmerald);
                        _btnMain.Effect = new DropShadowEffect { Color = ColEmerald, BlurRadius = 16, ShadowDepth = 3, Opacity = 0.28 };
                        _btnMain.Opacity = 1.0;
                        _txtBtnMain.Text = autoLaunch ? "已完成（正在启动 CareyDesk）" : "立即启动 CareyDesk";
                        if (autoLaunch)
                        {
                            LaunchInstalled();
                            _txtBtnMain.Text = "完成并关闭";
                        }
                    }));
                }
                catch (Exception ex)
                {
                    _installing = false;
                    Dispatcher.Invoke(new Action(delegate
                    {
                        _btnMain.Opacity = 1.0;
                        _txtPath.IsEnabled = true;
                        _txtBtnMain.Text = "重试安装";
                        _txtStatus.Text = "安装出错：" + ex.Message;
                        MessageBox.Show("安装过程中遇到错误：\n" + ex.Message, "CareyDesk 安装失败", MessageBoxButton.OK, MessageBoxImage.Error);
                    }));
                }
            });
        }

        private void LaunchInstalled()
        {
            try
            {
                if (File.Exists(_installedExePath))
                {
                    Process.Start(new ProcessStartInfo
                    {
                        FileName = _installedExePath,
                        WorkingDirectory = Path.GetDirectoryName(_installedExePath),
                        UseShellExecute = true
                    });
                }
            }
            catch { }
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

        private static void CreateShortcut(string lnkPath, string targetPath, string args, string workDir, string iconPath, string desc)
        {
            var shellType = Type.GetTypeFromProgID("WScript.Shell");
            dynamic shell = Activator.CreateInstance(shellType);
            dynamic shortcut = shell.CreateShortcut(lnkPath);
            shortcut.TargetPath = targetPath;
            if (!string.IsNullOrEmpty(args)) shortcut.Arguments = args;
            shortcut.WorkingDirectory = workDir;
            shortcut.IconLocation = iconPath + ",0";
            shortcut.Description = desc;
            shortcut.Save();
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
