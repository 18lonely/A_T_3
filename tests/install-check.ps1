<#
Cài thử, chạy thử rồi gỡ bộ cài RecMedia Director, và ghi kết quả từng bước.

  powershell -ExecutionPolicy Bypass -File tests\install-check.ps1 -Installer "target\release\bundle\nsis\RecMedia Director_0.2.0-beta_x64-setup.exe"

Bộ cài phát hành cài cho cả máy, nên phải chạy trong PowerShell mở bằng Run as administrator.
-Folder cài vào thư mục khác. -Keep để lại bản đã cài. -Identifier là mã định danh của bộ cài, chỉ đổi khi dựng bản thử riêng.
Bài này thử cả "Xóa dữ liệu ứng dụng", nên dừng ngay nếu tài khoản đang có dữ liệu của app.
#>
param([Parameter(Mandatory)][string]$Installer, [string]$Folder, [string]$Identifier = 'studio.recmedia.director', [switch]$Keep)
$ErrorActionPreference = 'Stop'
$name = 'RecMedia Director'
$exeName = 'recmedia-director.exe'
$roaming = Join-Path $env:APPDATA $name
$local = Join-Path $env:LOCALAPPDATA $name
$script:failed = 0

function Check([string]$what, [bool]$ok, [string]$detail = '') {
  if (-not $ok) { $script:failed++ }
  Write-Output ('[{0}] {1}{2}' -f $(if ($ok) { 'ĐẠT' } else { 'LỖI' }), $what, $(if ($detail) { " · $detail" }))
}
function Wait-For([scriptblock]$test, [int]$seconds) {
  $end = (Get-Date).AddSeconds($seconds)
  while ((Get-Date) -lt $end) { if (& $test) { return $true }; Start-Sleep -Milliseconds 250 }
  return [bool](& $test)
}
function Get-Entry {
  foreach ($hive in 'HKLM:', 'HKCU:') {
    $key = "$hive\Software\Microsoft\Windows\CurrentVersion\Uninstall\$name"
    if (Test-Path $key) { return Get-ItemProperty $key }
  }
}
function Install {
  $arguments = @('/S'); if ($Folder) { $arguments += "/D=$Folder" }
  return (Start-Process $Installer -ArgumentList $arguments -Wait -PassThru).ExitCode
}
function Uninstall([string]$dir, [string[]]$more = @()) {
  # Bộ gỡ tự chép ra thư mục tạm rồi chạy tiếp ở đó. Có _?= thì nó chạy tại chỗ, nên chờ được và có mã thoát.
  return (Start-Process (Join-Path $dir 'uninstall.exe') -ArgumentList (@('/S') + $more + "_?=$dir") -Wait -PassThru).ExitCode
}

$Installer = (Resolve-Path $Installer).Path
if (Get-Entry) { throw "$name đang được cài trên máy này. Gỡ trước rồi mới thử." }
if (Get-Process recmedia-director -ErrorAction SilentlyContinue) { throw "$name đang chạy. Thoát trước rồi mới thử." }
foreach ($path in $roaming, $local, "$env:APPDATA\$Identifier", "$env:LOCALAPPDATA\$Identifier") { if (Test-Path $path) { throw "Đang có dữ liệu ở $path. Bài thử không đụng vào dữ liệu có sẵn." } }

$size = (Get-Item $Installer).Length / 1MB
Check 'Bộ cài dưới 30 MB (NFR-06)' ($size -lt 30) ('{0:N1} MB' -f $size)

$code = Install
$entry = Get-Entry
Check 'Cài im lặng' ($code -eq 0 -and $null -ne $entry) "mã $code"
if (-not $entry) { exit 1 }
$dir = $entry.InstallLocation.Trim('"')
Write-Output "Thư mục cài: $dir"
Check 'Mục gỡ cài đặt ghi đúng' ($entry.DisplayName -eq $name -and $entry.Publisher -eq 'RecMedia') "$($entry.DisplayName) $($entry.DisplayVersion), $($entry.Publisher)"
foreach ($file in $exeName, 'uninstall.exe', 'Huong-dan-su-dung.html', 'licenses\Roboto.txt', 'licenses\Lucide.txt', 'licenses\YuNet.txt', 'licenses\Thu-vien-khac.txt') {
  Check "Có $file" (Test-Path (Join-Path $dir $file))
}
$extra = Get-ChildItem $dir -Recurse -File | Where-Object { $_.Name -match 'ffmpeg|sim|\.pdb$' }
Check 'Không lẫn ffmpeg, bộ giả lập hay file gỡ lỗi' (-not $extra) "$($extra.Name)"
$links = foreach ($menu in [Environment]::GetFolderPath('CommonPrograms'), [Environment]::GetFolderPath('Programs')) { Get-ChildItem $menu -Recurse -Filter "$name.lnk" -ErrorAction SilentlyContinue }
Check 'Có lối tắt trong Start' ([bool]$links) "$($links.FullName)"

# Thư mục cấu hình tạm, để app không đụng tới thiết bị hay dữ liệu của người dùng.
$temp = Join-Path $env:TEMP ('rmd-cai-' + [guid]::NewGuid().ToString('N').Substring(0, 8))
New-Item -ItemType Directory $temp | Out-Null
$env:RECMEDIA_DIRECTOR_CONFIG = $temp
$env:WEBVIEW2_USER_DATA_FOLDER = Join-Path $temp 'webview'
$app = Start-Process (Join-Path $dir $exeName) -PassThru
try {
Check 'App mở được cửa sổ' (Wait-For { $app.Refresh(); $app.MainWindowHandle -ne 0 } 20) "PID $($app.Id)"
Check 'App ghi được nhật ký' (Wait-For { Get-ChildItem (Join-Path $temp 'logs') -ErrorAction SilentlyContinue } 10)

$code = Install
$app.Refresh()
Check 'App đang chạy thì cài đè bị từ chối' ($code -eq 5) "mã $code"
Check 'App vẫn chạy sau lần cài đè' (-not $app.HasExited)
$code = Uninstall $dir
$app.Refresh()
Check 'App đang chạy thì gỡ bị từ chối' ($code -eq 5) "mã $code"
Check 'App vẫn chạy sau lần gỡ' (-not $app.HasExited)
Check 'File cài còn nguyên' (Test-Path (Join-Path $dir $exeName))
} finally {
  if (-not $app.HasExited) { Stop-Process -Id $app.Id -Force; $app.WaitForExit(10000) | Out-Null }
}
Remove-Item Env:RECMEDIA_DIRECTOR_CONFIG, Env:WEBVIEW2_USER_DATA_FOLDER
Wait-For { try { Remove-Item $temp -Recurse -Force; $true } catch { $false } } 10 | Out-Null

$code = Install
Check 'Cài đè khi app đã thoát' ($code -eq 0) "mã $code"
if ($Keep) { Write-Output 'Để lại bản đã cài (-Keep).'; exit $script:failed }

# Dữ liệu giả, kèm một kế hoạch người dùng lỡ lưu vào cùng thư mục.
function New-Data {
  New-Item -ItemType Directory -Force $roaming, "$roaming\logos", "$local\logs" | Out-Null
  foreach ($file in "$roaming\settings.toml", "$roaming\ptz.json", "$roaming\ptz.json.bad", "$roaming\logos\a.png", "$local\logs\phat-2026-01-01.jsonl", "$roaming\Bản tin.rmplan") { Set-Content -LiteralPath $file 'thử' }
}
New-Data
$code = Uninstall $dir
Remove-Item (Join-Path $dir 'uninstall.exe') -ErrorAction SilentlyContinue
Check 'Gỡ im lặng' ($code -eq 0 -and -not (Get-Entry) -and -not (Test-Path (Join-Path $dir $exeName))) "mã $code"
Check 'Gỡ thường giữ cài đặt và nhật ký' ((Test-Path "$roaming\ptz.json") -and (Test-Path "$local\logs"))
$left = Get-ChildItem $dir -Recurse -File -ErrorAction SilentlyContinue
Check 'Không sót file nào' (-not $left) "$($left.Name)"
$links = $links | Where-Object { Test-Path $_.FullName }
Check 'Đã xóa lối tắt' (-not $links)

$null = Install
$code = Uninstall $dir @('/DELETEAPPDATA')
Remove-Item (Join-Path $dir 'uninstall.exe') -ErrorAction SilentlyContinue
Check 'Chọn xóa dữ liệu thì cài đặt, mật khẩu và nhật ký mất hẳn' (-not (Test-Path "$roaming\settings.toml") -and -not (Test-Path "$roaming\ptz.json") -and -not (Test-Path "$roaming\ptz.json.bad") -and -not (Test-Path "$roaming\logos") -and -not (Test-Path $local))
Check 'Kế hoạch lưu cùng chỗ vẫn còn' (Test-Path -LiteralPath "$roaming\Bản tin.rmplan")
Remove-Item -LiteralPath "$roaming\Bản tin.rmplan" -ErrorAction SilentlyContinue
if ((Test-Path $roaming) -and -not (Get-ChildItem $roaming -Force)) { Remove-Item $roaming }
if ((Test-Path $dir) -and -not (Get-ChildItem $dir -Recurse -File -Force)) { Remove-Item $dir -Recurse }

Write-Output $(if ($script:failed) { "KẾT QUẢ: $($script:failed) mục LỖI" } else { 'KẾT QUẢ: tất cả ĐẠT' })
exit $script:failed
