# Stock TW 全功能自動化 Win32 E2E 測試腳本
# 測試前會自動備份使用者原本的 config.dat，測試結束後完整還原，不影響個人自選股資料。

$ErrorActionPreference = "Stop"

Add-Type -MemberDefinition '
[DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindowW(string lpClassName, string lpWindowName);
[DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr hWnd);
[DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr hWnd, int nCmdShow);
[DllImport("user32.dll")] public static extern bool IsIconic(IntPtr hWnd);
[DllImport("user32.dll")] public static extern bool GetLayeredWindowAttributes(IntPtr hwnd, out uint pcrKey, out byte pbAlpha, out uint pdwFlags);
[DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr hWnd, out RECT lpRect);
[DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr hWnd, out RECT lpRect);
[DllImport("user32.dll")] public static extern bool MoveWindow(IntPtr hWnd, int X, int Y, int nWidth, int nHeight, bool bRepaint);
[DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr hWnd, IntPtr hWndInsertAfter, int X, int Y, int cx, int cy, uint uFlags);
[DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
[DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr hWnd, uint Msg, IntPtr wParam, IntPtr lParam);
[DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr SendMessageW(IntPtr hWnd, uint Msg, IntPtr wParam, string lParam);
[DllImport("user32.dll")] public static extern IntPtr SendMessageW(IntPtr hWnd, uint Msg, IntPtr wParam, IntPtr lParam);
[DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr SendMessageW(IntPtr hWnd, uint Msg, IntPtr wParam, System.Text.StringBuilder lParam);
[DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr hWnd);
[DllImport("user32.dll")] public static extern bool SetProcessDpiAwarenessContext(IntPtr value);
[DllImport("user32.dll")] public static extern int GetWindowLongW(IntPtr hWnd, int nIndex);
[DllImport("user32.dll")] public static extern IntPtr GetDlgItem(IntPtr hDlg, int nIDDlgItem);
[DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern bool SetWindowTextW(IntPtr hWnd, string lpString);
[DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetWindowTextW(IntPtr hWnd, System.Text.StringBuilder lpString, int nMaxCount);
[DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindowExW(IntPtr hWndParent, IntPtr hWndChildAfter, string lpszClass, string lpszWindow);
[DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr hWnd, out uint lpdwProcessId);
[DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr hWnd, ref POINT lpPoint);
[DllImport("user32.dll")] public static extern IntPtr GetDC(IntPtr hWnd);
[DllImport("user32.dll")] public static extern int ReleaseDC(IntPtr hWnd, IntPtr hDC);
[DllImport("gdi32.dll")] public static extern uint GetPixel(IntPtr hdc, int nXPos, int nYPos);
public struct POINT { public int X; public int Y; }
public struct RECT { public int Left; public int Top; public int Right; public int Bottom; }
public static IntPtr FindProcessWindow(string cls, uint pid) {
    IntPtr cur = IntPtr.Zero;
    while ((cur = FindWindowExW(IntPtr.Zero, cur, cls, null)) != IntPtr.Zero) {
        uint wPid = 0;
        GetWindowThreadProcessId(cur, out wPid);
        if (wPid == pid && IsWindowVisible(cur)) {
            return cur;
        }
    }
    return IntPtr.Zero;
}
public static System.Collections.Generic.List<IntPtr> FindAllProcessWindows(string cls, uint pid) {
    var list = new System.Collections.Generic.List<IntPtr>();
    IntPtr cur = IntPtr.Zero;
    while ((cur = FindWindowExW(IntPtr.Zero, cur, cls, null)) != IntPtr.Zero) {
        uint wPid = 0;
        GetWindowThreadProcessId(cur, out wPid);
        if (wPid == pid && IsWindowVisible(cur)) {
            list.Add(cur);
        }
    }
    return list;
}
' -Name U32 -Namespace E2EFull

[void][E2EFull.U32]::SetProcessDpiAwarenessContext([IntPtr](-4))

function MakeLParam([int]$x, [int]$y) {
    return [IntPtr](($y -shl 16) -bor ($x -band 0xFFFF))
}

function ClickAt([IntPtr]$hwnd, [int]$x, [int]$y) {
    $lp = MakeLParam $x $y
    [void][E2EFull.U32]::PostMessageW($hwnd, 0x0201, [IntPtr]1, $lp) # WM_LBUTTONDOWN
    [void][E2EFull.U32]::PostMessageW($hwnd, 0x0202, [IntPtr]0, $lp) # WM_LBUTTONUP
}

function GetWindowTitle([IntPtr]$hwnd) {
    $sb = New-Object System.Text.StringBuilder 512
    [void][E2EFull.U32]::GetWindowTextW($hwnd, $sb, 512)
    return $sb.ToString()
}

function GetCtrlText([IntPtr]$dlg, [int]$id) {
    $ctrl = [E2EFull.U32]::GetDlgItem($dlg, $id)
    $sb = New-Object System.Text.StringBuilder 512
    [void][E2EFull.U32]::SendMessageW($ctrl, 0x000D, [IntPtr]512, $sb) # WM_GETTEXT
    return $sb.ToString()
}

function SetCtrlText([IntPtr]$dlg, [int]$id, [string]$text) {
    $ctrl = [E2EFull.U32]::GetDlgItem($dlg, $id)
    [void][E2EFull.U32]::SendMessageW($ctrl, 0x000C, [IntPtr]::Zero, $text) # WM_SETTEXT
    $wp = [IntPtr]((0x0300 -shl 16) -bor $id)
    [void][E2EFull.U32]::PostMessageW($dlg, 0x0111, $wp, $ctrl)
}

# 驗證子控制項「存在 + 可見 + 尺寸非零 + 完整落在父視窗客戶區內」，
# 用於抓「版面跑版 / 按鈕被推出視窗 / 比例錯誤」等問題。
function Assert-ChildInClient([IntPtr]$parent, [int]$childId, [string]$name) {
    $child = [E2EFull.U32]::GetDlgItem($parent, $childId)
    if ($child -eq [IntPtr]::Zero) { throw "FAIL: $name 子控制項 $childId 不存在!" }
    if (-not [E2EFull.U32]::IsWindowVisible($child)) { throw "FAIL: $name 子控制項 $childId 不可見 (跑版/被推出視窗)!" }
    $cr = New-Object E2EFull.U32+RECT
    [void][E2EFull.U32]::GetWindowRect($child, [ref]$cr)
    $cw = $cr.Right - $cr.Left; $ch = $cr.Bottom - $cr.Top
    if ($cw -le 0 -or $ch -le 0) { throw "FAIL: $name 子控制項 $childId 尺寸異常 ($cw x $ch)!" }
    # 父視窗客戶區換算為螢幕座標
    $client = New-Object E2EFull.U32+RECT
    [void][E2EFull.U32]::GetClientRect($parent, [ref]$client)
    $org = New-Object E2EFull.U32+POINT
    [void][E2EFull.U32]::ClientToScreen($parent, [ref]$org)
    $cl = $org.X; $ct = $org.Y
    $crr = $org.X + $client.Right; $cb = $org.Y + $client.Bottom
    if ($cr.Left -lt $cl -or $cr.Top -lt $ct -or $cr.Right -gt $crr -or $cr.Bottom -gt $cb) {
        throw "FAIL: $name 子控制項 $childId 超出客戶區 (跑版)! child=($($cr.Left),$($cr.Top),$($cr.Right),$($cr.Bottom)) client=($cl,$ct,$crr,$cb)"
    }
    Write-Host "  [layout OK] $name #$childId 在客戶區內 ($cw x $ch) @ ($($cr.Left),$($cr.Top))"
}

# 掃描父視窗「左上角圖示區」，統計琥珀色（警示）像素數，>0 代表圖示/驚嘆號確實被繪製。
# 用於抓「只剩外框、沒有驚嘆號」或圖示完全沒畫出的問題。
function Assert-IconRendered([IntPtr]$parent, [string]$name) {
    $dpi = [Math]::Max(96, [int][E2EFull.U32]::GetDpiForWindow($parent))
    $sc = { param($px) [int][Math]::Round($px * $dpi / 96.0) }
    $x0 = & $sc 18; $x1 = & $sc 54
    $y0 = & $sc 18; $y1 = & $sc 60
    $hdc = [E2EFull.U32]::GetDC($parent)
    $amber = 0
    for ($y = $y0; $y -le $y1; $y += 2) {
        for ($x = $x0; $x -le $x1; $x += 2) {
            $pix = [E2EFull.U32]::GetPixel($hdc, $x, $y)
            $r = $pix -band 0xFF; $g = ($pix -shr 8) -band 0xFF; $b = ($pix -shr 16) -band 0xFF
            if ($r -ge 170 -and $g -ge 90 -and $g -le 215 -and $b -le 90) { $amber++ }
        }
    }
    [void][E2EFull.U32]::ReleaseDC($parent, $hdc)
    if ($amber -lt 5) { throw "FAIL: $name 圖示未正確繪製 (琥珀像素=$amber，可能只剩外框/缺驚嘆號)!" }
    Write-Host "  [icon OK] $name 圖示已繪製 (琥珀像素=$amber)"
}

# 取父視窗客戶區「頂部中段」的背景像素（避開左側圖示與底部按鈕），回傳 "R,G,B"。
# 注意：GetDC(hwnd) 回傳「客戶區原點」DC，GetPixel 使用客戶座標（非螢幕座標）。
function Get-ClientBgColor([IntPtr]$parent) {
    $client = New-Object E2EFull.U32+RECT
    [void][E2EFull.U32]::GetClientRect($parent, [ref]$client)
    $sx = [int]($client.Right / 2)
    $sy = 4
    $hdc = [E2EFull.U32]::GetDC($parent)
    $pix = [E2EFull.U32]::GetPixel($hdc, $sx, $sy)
    [void][E2EFull.U32]::ReleaseDC($parent, $hdc)
    $r = $pix -band 0xFF; $g = ($pix -shr 8) -band 0xFF; $b = ($pix -shr 16) -band 0xFF
    return "$r,$g,$b"
}

function Get-WindowAlpha([IntPtr]$hwnd) {
    $exStyle = [E2EFull.U32]::GetWindowLongW($hwnd, -20)
    if (($exStyle -band 0x00080000) -eq 0) { return -1 } # WS_EX_LAYERED missing
    [uint32]$crKey = 0
    [byte]$alpha = 0
    [uint32]$flags = 0
    if (-not [E2EFull.U32]::GetLayeredWindowAttributes($hwnd, [ref]$crKey, [ref]$alpha, [ref]$flags)) {
        return -1
    }
    return [int]$alpha
}

function Wait-Window([string]$cls, [int]$timeoutMs = 5000, [uint32]$ProcessId = 0) {
    $sw = [System.Diagnostics.Stopwatch]::StartNew()
    while ($sw.ElapsedMilliseconds -lt $timeoutMs) {
        if ($ProcessId -ne 0) {
            $h = [E2EFull.U32]::FindProcessWindow($cls, $ProcessId)
            if ($h -ne [IntPtr]::Zero) { return $h }
        } else {
            $h = [E2EFull.U32]::FindWindowW($cls, [NullString]::Value)
            if ($h -ne [IntPtr]::Zero -and [E2EFull.U32]::IsWindowVisible($h)) { return $h }
        }
        Start-Sleep -Milliseconds 100
    }
    return [IntPtr]::Zero
}

function Wait-WindowClosed([string]$cls, [int]$timeoutMs = 4000, [uint32]$ProcessId = 0) {
    $sw = [System.Diagnostics.Stopwatch]::StartNew()
    while ($sw.ElapsedMilliseconds -lt $timeoutMs) {
        if ($ProcessId -ne 0) {
            $h = [E2EFull.U32]::FindProcessWindow($cls, $ProcessId)
        } else {
            $h = [E2EFull.U32]::FindWindowW($cls, [NullString]::Value)
        }
        if ($h -eq [IntPtr]::Zero) { return $true }
        Start-Sleep -Milliseconds 100
    }
    return $false
}

function GetTopBarCoords([IntPtr]$main) {
    $rc = New-Object E2EFull.U32+RECT
    [void][E2EFull.U32]::GetClientRect($main, [ref]$rc)
    $dpi = [Math]::Max(96, [int][E2EFull.U32]::GetDpiForWindow($main))
    $sc = { param($px) [int][Math]::Round($px * $dpi / 96.0) }
    $w = $rc.Right - $rc.Left
    $style = [E2EFull.U32]::GetWindowLongW($main, -16)
    $isFloating = (($style -band 0x00C00000) -eq 0)
    $isCompact = $isFloating -or ($w -lt (& $sc 340))

    $pad = & $sc 10
    $topY = (& $sc 8) + (& $sc 12)
    $rx = $w - $pad
    $closeX = 0
    if ($isFloating) {
        $closeX = $rx - (& $sc 11)
        $rx -= (& $sc 22) + (& $sc 4)
    }
    $setX = $rx - (& $sc 16); $rx -= (& $sc 32) + (& $sc 4)
    $addX = $rx - (& $sc 11); $rx -= (& $sc 22) + (& $sc 4)
    $refX = $rx - (& $sc 11); $rx -= (& $sc 22) + (& $sc 4)
    $pinX = 0
    if (-not $isCompact) {
        $pinX = $rx - (& $sc 14); $rx -= (& $sc 28) + (& $sc 4)
    }
    $floatX = $rx - (& $sc 18); $rx -= (& $sc 36) + (& $sc 4)
    $stdX   = $rx - (& $sc 17)

    return @{
        W=$w; H=($rc.Bottom - $rc.Top); DPI=$dpi; Floating=$isFloating; TopY=$topY;
        CloseX=$closeX; SetX=$setX; AddX=$addX; RefX=$refX; PinX=$pinX; FloatX=$floatX; StdX=$stdX
    }
}

if (Get-Process -Name simple_stock -ErrorAction SilentlyContinue) {
    throw "FAIL: simple_stock.exe is already running! Please close it before running E2E tests."
}

$exe = Join-Path $PSScriptRoot "..\target\release\simple_stock.exe"
$cfgPath = "$env:APPDATA\tgsastudio\simple_stock\config\config.dat"
$cfgDir = Split-Path $cfgPath -Parent
$preExistingBaks = @()
$backupPath = "$env:TEMP\stock_tw_config_e2e_backup.dat"
$hadBackup = $false
$cfgPrepared = $false

$runRegPath = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Run"
$runRegName = "Stock TW"
$origAutoStart = $null
$hadOrigAutoStart = $false
$regBackedUp = $false

$proc = $null
try {
    $preExistingBaks = @(Get-ChildItem "$cfgDir\config.dat*.bak" -ErrorAction SilentlyContinue | Select-Object -ExpandProperty FullName)
    if ((Test-Path $backupPath) -and -not (Test-Path $cfgPath)) {
        throw "FAIL: Orphaned E2E backup found at '$backupPath' while '$cfgPath' is missing! Please restore '$cfgPath' from '$backupPath' manually before re-running E2E tests."
    }
    if (Test-Path $cfgPath) {
        Copy-Item $cfgPath $backupPath -Force
        $hadBackup = $true
        Remove-Item $cfgPath -Force
    }
    $cfgPrepared = $true

    try {
        $regProps = Get-ItemProperty -Path $runRegPath -Name $runRegName -ErrorAction SilentlyContinue
        if ($null -ne $regProps -and $null -ne $regProps.$runRegName) {
            $origAutoStart = $regProps.$runRegName
            $hadOrigAutoStart = $true
            Remove-ItemProperty -Path $runRegPath -Name $runRegName -ErrorAction SilentlyContinue
        }
    } catch {}
    $regBackedUp = $true
    # 1. 全新啟動（預設 Standard 模式）
    $proc = Start-Process $exe -PassThru
    $main = Wait-Window "StockTW_MainWindow_v2" 6000 -ProcessId $proc.Id
    if ($main -eq [IntPtr]::Zero) { throw "FAIL: Main window did not appear!" }
    Start-Sleep -Milliseconds 1500
    $c = GetTopBarCoords $main
    if ($c.Floating) { throw "FAIL: Default launch should be Standard mode!" }
    if ($c.W -le 0 -or $c.H -le 0) { throw "FAIL: Main window client size invalid ($($c.W)x$($c.H))!" }
    Write-Host "[PASS] 1. Fresh launch visible (Standard=$($c.Floating -eq $false), Size=$($c.W)x$($c.H), DPI=$($c.DPI))"

    # 2. 切換兩種視窗模式（標準 -> 浮動 -> 標準）並驗證 WS_EX_LAYERED 透明度切換
    $stdAlpha0 = Get-WindowAlpha $main
    if ($stdAlpha0 -ne 255) { throw "FAIL: Standard mode should be 100% opaque (alpha=255), got $stdAlpha0" }
    ClickAt $main $c.FloatX $c.TopY
    Start-Sleep -Milliseconds 400
    $c3 = GetTopBarCoords $main
    if (-not $c3.Floating) { throw "FAIL: Floating mode did not remove WS_CAPTION!" }
    $floatAlpha0 = Get-WindowAlpha $main
    if ($floatAlpha0 -lt 0 -or $floatAlpha0 -ge 255) {
        throw "FAIL: Floating mode should apply layered translucency (alpha < 255), got $floatAlpha0"
    }

    ClickAt $main $c3.StdX $c3.TopY
    Start-Sleep -Milliseconds 400
    $c = GetTopBarCoords $main
    if ($c.Floating) { throw "FAIL: Standard mode did not restore WS_CAPTION!" }
    $stdAlpha1 = Get-WindowAlpha $main
    if ($stdAlpha1 -ne 255) { throw "FAIL: Returning to Standard mode did not restore opaque alpha=255, got $stdAlpha1" }
    Write-Host "[PASS] 2. Both view modes switched cleanly (Std alpha=$stdAlpha0 -> Floating alpha=$floatAlpha0 -> Std alpha=$stdAlpha1)"

    # 3. 置頂切換驗證（WS_EX_TOPMOST = 0x00000008）
    $beforeTop = (([E2EFull.U32]::GetWindowLongW($main, -20)) -band 0x8) -ne 0
    ClickAt $main $c.PinX $c.TopY
    Start-Sleep -Milliseconds 250
    $after1 = (([E2EFull.U32]::GetWindowLongW($main, -20)) -band 0x8) -ne 0
    if ($after1 -eq $beforeTop) { throw "FAIL: Always-on-top did not toggle on first click!" }
    ClickAt $main $c.PinX $c.TopY
    Start-Sleep -Milliseconds 250
    $after2 = (([E2EFull.U32]::GetWindowLongW($main, -20)) -band 0x8) -ne 0
    if ($after2 -ne $beforeTop) { throw "FAIL: Always-on-top did not toggle back on second click!" }
    Write-Host "[PASS] 3. Always-on-top toggled cleanly ($beforeTop -> $after1 -> $after2)"

    # 4. 新增自選股（先驗證無效代碼 999999 會攔截並停留視窗，再加入 2454 並設定持股數量 100 / 成本 1000）
    ClickAt $main $c.AddX $c.TopY
    $addDlg = Wait-Window "StockTW_AddStockDlg_v2" 4000 -ProcessId $proc.Id
    if ($addDlg -eq [IntPtr]::Zero) { throw "FAIL: Add Stock dialog did not open!" }
    SetCtrlText $addDlg 201 "999999"
    # 持股/成本須先填入（空欄位會觸發數字格式驗證之 modal 而阻擋，不會走到代碼驗證）
    SetCtrlText $addDlg 205 "100"
    SetCtrlText $addDlg 206 "1000"
    [void][E2EFull.U32]::PostMessageW($addDlg, 0x0111, [IntPtr]207, [IntPtr]::Zero) # ID_ADD_DIRECT
    $errStatus = ""
    for ($i = 0; $i -lt 150; $i++) {
        $errStatus = GetCtrlText $addDlg 209
        if ($errStatus -match "查無|找不到|not found|見つかり") { break }
        Start-Sleep -Milliseconds 100
    }
    if ($errStatus -notmatch "查無|找不到|not found|見つかり") {
        throw "FAIL: Invalid symbol 999999 did not show error status! Got: '$errStatus'"
    }
    SetCtrlText $addDlg 201 "2454"
    [void][E2EFull.U32]::PostMessageW($addDlg, 0x0111, [IntPtr]207, [IntPtr]::Zero) # ID_ADD_DIRECT
    if (-not (Wait-WindowClosed "StockTW_AddStockDlg_v2" 6000 -ProcessId $proc.Id)) { throw "FAIL: Add Stock dialog did not close after adding!" }
    Write-Host "[PASS] 4. Invalid symbol 999999 rejected, then added stock 2454 with position (100 @ 1000)"

    # 4b. 重複加入已存在的 2454 應被阻擋並彈出提示，且不關閉新增視窗
    ClickAt $main $c.AddX $c.TopY
    $addDup = Wait-Window "StockTW_AddStockDlg_v2" 4000 -ProcessId $proc.Id
    if ($addDup -eq [IntPtr]::Zero) { throw "FAIL: Add Stock dialog did not reopen for duplicate test!" }
    SetCtrlText $addDup 201 "2454"
    [void][E2EFull.U32]::PostMessageW($addDup, 0x0111, [IntPtr]207, [IntPtr]::Zero) # ID_ADD_DIRECT
    $msgBox = Wait-Window "StockTW_MsgBoxDlg_v1" 3000 -ProcessId $proc.Id
    if ($msgBox -eq [IntPtr]::Zero) { throw "FAIL: Duplicate stock themed warning dialog did not appear!" }
    Start-Sleep -Milliseconds 150
    # 版面驗證：自繪訊息框「確定」按鈕(ID_MSG_OK=1) 必須可見且完整落在客戶區內（抓跑版/按鈕被推出）
    Assert-ChildInClient $msgBox 1 "MsgBox(確定)"
    Assert-IconRendered $msgBox "MsgBox(深色)"
    # 色彩驗證：預設深色模式下，訊息框背景應為深色（各通道 < 100）
    $dbg = Get-ClientBgColor $msgBox
    $parts = $dbg -split ','
    if (([int]$parts[0]) -ge 100 -or ([int]$parts[1]) -ge 100 -or ([int]$parts[2]) -ge 100) {
        throw "FAIL: 深色模式下 MsgBox 背景非深色! RGB=$dbg"
    }
    Write-Host "  [theme OK] 深色 MsgBox 背景 RGB=$dbg"
    [void][E2EFull.U32]::PostMessageW($msgBox, 0x0010, [IntPtr]::Zero, [IntPtr]::Zero) # WM_CLOSE themed msgbox
    Start-Sleep -Milliseconds 250
    if ((Wait-Window "StockTW_AddStockDlg_v2" 500 -ProcessId $proc.Id) -eq [IntPtr]::Zero) { throw "FAIL: Add Stock dialog closed unexpectedly on duplicate!" }
    [void][E2EFull.U32]::PostMessageW($addDup, 0x0010, [IntPtr]::Zero, [IntPtr]::Zero) # WM_CLOSE AddStockDlg
    if (-not (Wait-WindowClosed "StockTW_AddStockDlg_v2" 3000 -ProcessId $proc.Id)) { throw "FAIL: Add Stock dialog did not close!" }
    Write-Host "[PASS] 4b. Duplicate stock 2454 blocked with warning dialog"

    # 5. 新增自選股（線上搜尋 MSFT + Esc 鍵關閉）
    ClickAt $main $c.AddX $c.TopY
    $addDlg2 = Wait-Window "StockTW_AddStockDlg_v2" 4000 -ProcessId $proc.Id
    SetCtrlText $addDlg2 201 "MSFT"
    [void][E2EFull.U32]::PostMessageW($addDlg2, 0x0111, [IntPtr]202, [IntPtr]::Zero) # ID_ADD_SEARCH
    $lb = [E2EFull.U32]::GetDlgItem($addDlg2, 208)
    $foundCount = 0
    for ($i = 0; $i -lt 50; $i++) {
        $foundCount = [int][E2EFull.U32]::SendMessageW($lb, 0x018B, [IntPtr]::Zero, [IntPtr]::Zero) # LB_GETCOUNT
        if ($foundCount -gt 0) { break }
        Start-Sleep -Milliseconds 100
    }
    if ($foundCount -le 0) { throw "FAIL: Online stock search returned 0 results!" }
    [void][E2EFull.U32]::PostMessageW($addDlg2, 0x0111, [IntPtr]2, [IntPtr]::Zero) # IDCANCEL (Esc)
    if (-not (Wait-WindowClosed "StockTW_AddStockDlg_v2" 3000 -ProcessId $proc.Id)) { throw "FAIL: Add Stock dialog did not close on Esc!" }
    Write-Host "[PASS] 5. Online search returned $foundCount results for MSFT and closed via Esc"

    # 6. 編輯現有自選股持股（驗證無效/單邊輸入警示與保留輸入 -> 輸入 500 @ 900 -> 驗證即時預覽 -> 儲存）
    $dpi = $c.DPI
    $sc = { param($px) [int][Math]::Round($px * $dpi / 96.0) }
    $cardX = [int]($c.W / 2)
    $cardY = & $sc 168
    [void][E2EFull.U32]::PostMessageW($main, 0x0203, [IntPtr]1, (MakeLParam $cardX $cardY)) # WM_LBUTTONDBLCLK
    $epDlg = Wait-Window "StockTW_EditPosDlg_v2" 4000 -ProcessId $proc.Id
    if ($epDlg -eq [IntPtr]::Zero) { throw "FAIL: Edit Position dialog did not open!" }

    # 6a. 無效輸入（負數股數 "-5"）與單邊輸入（"100" / "0"）應跳警示且保留輸入不關閉
    SetCtrlText $epDlg 101 "-5"
    SetCtrlText $epDlg 102 "900"
    [void][E2EFull.U32]::PostMessageW($epDlg, 0x0111, [IntPtr]104, [IntPtr]::Zero) # ID_EP_SAVE
    $epWarn1 = Wait-Window "StockTW_MsgBoxDlg_v1" 3000 -ProcessId $proc.Id
    if ($epWarn1 -eq [IntPtr]::Zero) { throw "FAIL: Negative shares '-5' did not trigger warning dialog!" }
    [void][E2EFull.U32]::PostMessageW($epWarn1, 0x0111, [IntPtr]1, [IntPtr]::Zero) # IDOK
    [void](Wait-WindowClosed "StockTW_MsgBoxDlg_v1" 3000 -ProcessId $proc.Id)
    Start-Sleep -Milliseconds 120
    if ([E2EFull.U32]::FindProcessWindow("StockTW_EditPosDlg_v2", [uint32]$proc.Id) -ne $epDlg) {
        throw "FAIL: Edit Position dialog closed unexpectedly on invalid negative shares!"
    }
    if ((GetCtrlText $epDlg 101).Trim() -ne "-5" -or (GetCtrlText $epDlg 102).Trim() -ne "900") {
        throw "FAIL: Edit Position did not retain user input after invalid-shares warning!"
    }

    SetCtrlText $epDlg 101 "100"
    SetCtrlText $epDlg 102 "0"
    [void][E2EFull.U32]::PostMessageW($epDlg, 0x0111, [IntPtr]104, [IntPtr]::Zero) # ID_EP_SAVE
    $epWarn2 = Wait-Window "StockTW_MsgBoxDlg_v1" 3000 -ProcessId $proc.Id
    if ($epWarn2 -eq [IntPtr]::Zero) { throw "FAIL: One-sided position (100 / 0) did not trigger warning dialog!" }
    [void][E2EFull.U32]::PostMessageW($epWarn2, 0x0111, [IntPtr]1, [IntPtr]::Zero) # IDOK
    [void](Wait-WindowClosed "StockTW_MsgBoxDlg_v1" 3000 -ProcessId $proc.Id)
    Start-Sleep -Milliseconds 120
    if ([E2EFull.U32]::FindProcessWindow("StockTW_EditPosDlg_v2", [uint32]$proc.Id) -ne $epDlg) {
        throw "FAIL: Edit Position dialog closed unexpectedly on partial position!"
    }
    if ((GetCtrlText $epDlg 101).Trim() -ne "100" -or (GetCtrlText $epDlg 102).Trim() -ne "0") {
        throw "FAIL: Edit Position did not retain user input after partial-position warning!"
    }

    SetCtrlText $epDlg 101 "500"
    SetCtrlText $epDlg 102 "900"
    Start-Sleep -Milliseconds 250
    $preview = GetCtrlText $epDlg 103
    if ([string]::IsNullOrWhiteSpace($preview)) { throw "FAIL: Edit Position live preview is empty!" }
    if ($preview -notmatch "450,000") { throw "FAIL: Edit Position live preview missing expected 450,000 cost basis! Got: '$preview'" }
    [void][E2EFull.U32]::PostMessageW($epDlg, 0x0111, [IntPtr]104, [IntPtr]::Zero) # ID_EP_SAVE
    if (-not (Wait-WindowClosed "StockTW_EditPosDlg_v2" 3000 -ProcessId $proc.Id)) { throw "FAIL: Edit Position dialog did not close on Save!" }
    # 重新開啟 EditPosDlg 驗證 500 @ 900 真實落盤持久化
    Start-Sleep -Milliseconds 150
    [void][E2EFull.U32]::PostMessageW($main, 0x0203, [IntPtr]1, (MakeLParam $cardX $cardY)) # WM_LBUTTONDBLCLK
    $epVerify = Wait-Window "StockTW_EditPosDlg_v2" 4000 -ProcessId $proc.Id
    if ($epVerify -eq [IntPtr]::Zero) { throw "FAIL: Edit Position dialog did not reopen to verify persistence!" }
    $savedShares = (GetCtrlText $epVerify 101).Trim()
    $savedCost = GetCtrlText $epVerify 102
    if ($savedShares -ne "500" -or $savedCost -notmatch "900") {
        throw "FAIL: Edit Position did not persist! Expected shares='500', cost~'900', got shares='$savedShares', cost='$savedCost'"
    }
    [void][E2EFull.U32]::PostMessageW($epVerify, 0x0111, [IntPtr]2, [IntPtr]::Zero) # IDCANCEL
    if (-not (Wait-WindowClosed "StockTW_EditPosDlg_v2" 3000 -ProcessId $proc.Id)) { throw "FAIL: Edit Position verification dialog did not close!" }
    Write-Host "[PASS] 6. Edit Position invalid/partial input retention, save, persistence (500 @ 900), & live preview verified: '$preview'"

    # 7. 設定對話框（四分頁切換驗證 + Windows 開機自動啟動寫入/移除 + GitHub 更新檢查 + 切換語系為英文）
    ClickAt $main $c.SetX $c.TopY
    $setDlg = Wait-Window "StockTW_SettingsDlg_v2" 4000 -ProcessId $proc.Id
    if ($setDlg -eq [IntPtr]::Zero) { throw "FAIL: Settings dialog did not open!" }

    # 驗證預設開啟於分頁 0（一般）：語系與自動啟動可視，其他分頁控制項隱藏
    $hLang = [E2EFull.U32]::GetDlgItem($setDlg, 305)
    $hAuto = [E2EFull.U32]::GetDlgItem($setDlg, 315)
    $hColor = [E2EFull.U32]::GetDlgItem($setDlg, 306)
    $hRefresh = [E2EFull.U32]::GetDlgItem($setDlg, 301)
    $hCheckUpd = [E2EFull.U32]::GetDlgItem($setDlg, 310)
    if (-not [E2EFull.U32]::IsWindowVisible($hLang) -or -not [E2EFull.U32]::IsWindowVisible($hAuto)) {
        throw "FAIL: General tab controls should be visible initially!"
    }
    if ([E2EFull.U32]::IsWindowVisible($hColor) -or [E2EFull.U32]::IsWindowVisible($hRefresh) -or [E2EFull.U32]::IsWindowVisible($hCheckUpd)) {
        throw "FAIL: Non-active tab controls should be hidden on General tab!"
    }

    # 驗證語系下拉選單僅含 5 項（Auto / 繁中 / 簡中 / En / 日文），勾選 Windows 自動啟動並切換語系為英文
    $langCount = [int][E2EFull.U32]::SendMessageW($hLang, 0x0146, [IntPtr]::Zero, [IntPtr]::Zero) # CB_GETCOUNT
    if ($langCount -ne 5) {
        throw "FAIL: Expected 5 language options (Auto + 4 languages), got $langCount"
    }
    [void][E2EFull.U32]::SendMessageW($hAuto, 0x00F1, [IntPtr]1, [IntPtr]::Zero) # BM_SETCHECK = BST_CHECKED
    [void][E2EFull.U32]::SendMessageW($hLang, 0x014E, [IntPtr]3, [IntPtr]::Zero) # CB_SETCURSEL = English

    # 切換分頁 1（外觀）：調整浮動透明度為 75% (index 3) 並選擇淺色主題
    [void][E2EFull.U32]::PostMessageW($setDlg, 0x0111, [IntPtr]321, [IntPtr]::Zero) # ID_SET_TAB_APPEARANCE
    Start-Sleep -Milliseconds 120
    if (-not [E2EFull.U32]::IsWindowVisible($hColor) -or [E2EFull.U32]::IsWindowVisible($hLang)) {
        throw "FAIL: Appearance tab switch failed!"
    }
    $hOpacity = [E2EFull.U32]::GetDlgItem($setDlg, 307) # ID_SET_OPACITY
    [void][E2EFull.U32]::SendMessageW($hOpacity, 0x014E, [IntPtr]3, [IntPtr]::Zero) # CB_SETCURSEL = 3 (75%)
    # 切換「介面顏色」單選鈕至「淺色」(ID_SET_DARK=308 取消、ID_SET_LIGHT=330 選取，後續步驟於淺色下驗證)
    $hDark = [E2EFull.U32]::GetDlgItem($setDlg, 308)
    $hLight = [E2EFull.U32]::GetDlgItem($setDlg, 330)
    [void][E2EFull.U32]::SendMessageW($hDark, 0x00F1, [IntPtr]0, [IntPtr]::Zero) # BM_SETCHECK = BST_UNCHECKED
    [void][E2EFull.U32]::SendMessageW($hLight, 0x00F1, [IntPtr]1, [IntPtr]::Zero) # BM_SETCHECK = BST_CHECKED

    # 切換分頁 2（刷新）
    [void][E2EFull.U32]::PostMessageW($setDlg, 0x0111, [IntPtr]322, [IntPtr]::Zero) # ID_SET_TAB_REFRESH
    Start-Sleep -Milliseconds 120
    if (-not [E2EFull.U32]::IsWindowVisible($hRefresh) -or [E2EFull.U32]::IsWindowVisible($hColor)) {
        throw "FAIL: Refresh tab switch failed!"
    }

    # 切換分頁 3（關於）並即時檢查 GitHub Release 更新
    [void][E2EFull.U32]::PostMessageW($setDlg, 0x0111, [IntPtr]323, [IntPtr]::Zero) # ID_SET_TAB_ABOUT
    Start-Sleep -Milliseconds 120
    if (-not [E2EFull.U32]::IsWindowVisible($hCheckUpd) -or [E2EFull.U32]::IsWindowVisible($hRefresh)) {
        throw "FAIL: About tab switch failed!"
    }
    [void][E2EFull.U32]::PostMessageW($setDlg, 0x0111, [IntPtr]310, [IntPtr]::Zero) # ID_SET_CHECK_UPD
    $updText = ""
    for ($i = 0; $i -lt 50; $i++) {
        $updText = GetCtrlText $setDlg 311
        if ($updText -match "v\d+\.\d+\.\d+") { break }
        Start-Sleep -Milliseconds 100
    }
    if ($updText -notmatch "v\d+\.\d+\.\d+") { throw "FAIL: GitHub update check did not return version! Got: '$updText'" }

    # 儲存設定並驗證 Windows 自動啟動機碼已寫入
    [void][E2EFull.U32]::PostMessageW($setDlg, 0x0111, [IntPtr]313, [IntPtr]::Zero) # ID_SET_SAVE
    if (-not (Wait-WindowClosed "StockTW_SettingsDlg_v2" 3000 -ProcessId $proc.Id)) { throw "FAIL: Settings dialog did not close on Save!" }
    $regAfterOn = (Get-ItemProperty -Path $runRegPath -Name $runRegName -ErrorAction SilentlyContinue).$runRegName
    if ([string]::IsNullOrWhiteSpace($regAfterOn)) {
        throw "FAIL: Windows auto-start registry value was not written on Save!"
    }

    # 重新開啟設定驗證英文語系標題重繪與自動啟動核取狀態，取消勾選並切換至日文驗證多語系更新，最後切回英文
    Start-Sleep -Milliseconds 200
    ClickAt $main $c.SetX $c.TopY
    $setDlg2 = Wait-Window "StockTW_SettingsDlg_v2" 4000 -ProcessId $proc.Id
    if ($setDlg2 -eq [IntPtr]::Zero) { throw "FAIL: Settings dialog did not reopen!" }
    $setTitle = GetWindowTitle $setDlg2
    if ($setTitle -ne "Settings") {
        throw "FAIL: Language switch to English did not apply to Settings title! Expected 'Settings', got '$setTitle'"
    }
    $hAuto2 = [E2EFull.U32]::GetDlgItem($setDlg2, 315)
    $chkState = [int][E2EFull.U32]::SendMessageW($hAuto2, 0x00F0, [IntPtr]::Zero, [IntPtr]::Zero) # BM_GETCHECK
    if ($chkState -ne 1) { throw "FAIL: Auto-start checkbox did not reflect enabled registry state (got $chkState)!" }
    [void][E2EFull.U32]::SendMessageW($hAuto2, 0x00F1, [IntPtr]0, [IntPtr]::Zero) # BM_SETCHECK = BST_UNCHECKED
    $hLang2 = [E2EFull.U32]::GetDlgItem($setDlg2, 305)
    [void][E2EFull.U32]::SendMessageW($hLang2, 0x014E, [IntPtr]4, [IntPtr]::Zero) # CB_SETCURSEL = Japanese
    [void][E2EFull.U32]::PostMessageW($setDlg2, 0x0111, [IntPtr]313, [IntPtr]::Zero) # ID_SET_SAVE
    if (-not (Wait-WindowClosed "StockTW_SettingsDlg_v2" 3000 -ProcessId $proc.Id)) { throw "FAIL: Settings dialog did not close on second Save!" }
    $regAfterOff = (Get-ItemProperty -Path $runRegPath -Name $runRegName -ErrorAction SilentlyContinue).$runRegName
    if (-not [string]::IsNullOrWhiteSpace($regAfterOff)) {
        throw "FAIL: Windows auto-start registry value was not removed when unchecked!"
    }
    Start-Sleep -Milliseconds 200
    ClickAt $main $c.SetX $c.TopY
    $setDlgJa = Wait-Window "StockTW_SettingsDlg_v2" 4000 -ProcessId $proc.Id
    if ($setDlgJa -eq [IntPtr]::Zero) { throw "FAIL: Settings dialog did not reopen for Japanese verification!" }
    $jaTabApp = GetCtrlText $setDlgJa 321
    $jaTabRef = GetCtrlText $setDlgJa 322
    $jaSave = GetCtrlText $setDlgJa 313
    if ($jaTabApp -ne "外観" -or $jaTabRef -ne "更新" -or $jaSave -ne "保存") {
        throw "FAIL: Japanese language switch did not update dialog controls! Got app='$jaTabApp', ref='$jaTabRef', save='$jaSave'"
    }
    $hLangJa = [E2EFull.U32]::GetDlgItem($setDlgJa, 305)
    [void][E2EFull.U32]::SendMessageW($hLangJa, 0x014E, [IntPtr]3, [IntPtr]::Zero) # Restore English
    [void][E2EFull.U32]::PostMessageW($setDlgJa, 0x0111, [IntPtr]313, [IntPtr]::Zero) # ID_SET_SAVE
    if (-not (Wait-WindowClosed "StockTW_SettingsDlg_v2" 3000 -ProcessId $proc.Id)) { throw "FAIL: Settings dialog did not close after restoring language!" }
    Write-Host "[PASS] 7. Settings 4-tab switch, En/Ja language verification, 75% opacity, auto-start toggle (ON/OFF), & GitHub update check succeeded: '$updText'"

    # 7c. 淺色主題驗證：此時 App 已切為淺色，再觸發一次重複股票自繪警示框，
    #     驗證版面（按鈕在客戶區內）且背景為淺色（各通道 > 200），確認有跟著深/淺色設定走。
    ClickAt $main $c.AddX $c.TopY
    $addLight = Wait-Window "StockTW_AddStockDlg_v2" 4000 -ProcessId $proc.Id
    if ($addLight -eq [IntPtr]::Zero) { throw "FAIL: Add Stock dialog did not open for light-mode test!" }
    SetCtrlText $addLight 201 "2454"
    [void][E2EFull.U32]::PostMessageW($addLight, 0x0111, [IntPtr]207, [IntPtr]::Zero) # ID_ADD_DIRECT
    $msgLight = Wait-Window "StockTW_MsgBoxDlg_v1" 3000 -ProcessId $proc.Id
    if ($msgLight -eq [IntPtr]::Zero) { throw "FAIL: Light-mode themed warning dialog did not appear!" }
    Start-Sleep -Milliseconds 150
    Assert-ChildInClient $msgLight 1 "MsgBox(淺色確定)"
    Assert-IconRendered $msgLight "MsgBox(淺色)"
    $lbg = Get-ClientBgColor $msgLight
    $lp = $lbg -split ','
    if (([int]$lp[0]) -le 200 -or ([int]$lp[1]) -le 200 -or ([int]$lp[2]) -le 200) {
        throw "FAIL: 淺色模式下 MsgBox 背景非淺色! RGB=$lbg"
    }
    Write-Host "  [theme OK] 淺色 MsgBox 背景 RGB=$lbg"
    [void][E2EFull.U32]::PostMessageW($msgLight, 0x0010, [IntPtr]::Zero, [IntPtr]::Zero) # WM_CLOSE
    Start-Sleep -Milliseconds 150
    [void][E2EFull.U32]::PostMessageW($addLight, 0x0010, [IntPtr]::Zero, [IntPtr]::Zero) # WM_CLOSE addDlg
    if (-not (Wait-WindowClosed "StockTW_AddStockDlg_v2" 3000 -ProcessId $proc.Id)) { throw "FAIL: Add Stock dialog did not close after light test!" }
    Write-Host "[PASS] 7c. Light theme themed msgbox layout + color verified (RGB=$lbg)"

    # 8. 篩選分頁（台股 / 美股 / 匯率）、捲動後分頁點擊不被後方卡片攔截、匯率對話框與立即刷新
    # 先向下捲動使第一張卡片部分超出 list_top，再雙擊「美股」分頁，驗證不會誤觸後方卡片的編輯持股視窗
    $wheelWp = [IntPtr]((-60 -band 0xFFFF) -shl 16)
    [void][E2EFull.U32]::PostMessageW($main, 0x020A, $wheelWp, (MakeLParam ([int]($c.W / 2)) (& $sc 140))) # WM_MOUSEWHEEL
    Start-Sleep -Milliseconds 120
    $filterY = (& $sc 8) + (& $sc 24) + (& $sc 12) + (& $sc 12)
    [void][E2EFull.U32]::PostMessageW($main, 0x0203, [IntPtr]1, (MakeLParam (& $sc 80) $filterY)) # DblClk US tab
    Start-Sleep -Milliseconds 200
    if ([E2EFull.U32]::FindWindowW("StockTW_EditPosDlg_v2", [NullString]::Value) -ne [IntPtr]::Zero) {
        throw "FAIL: Scrolled stock card intercepted click on filter tab!"
    }
    ClickAt $main (& $sc 80) $filterY    # US tab
    Start-Sleep -Milliseconds 120
    ClickAt $main (& $sc 142) $filterY   # FX tab
    Start-Sleep -Milliseconds 600
    # 驗證匯率分頁按 ＋ 開啟「新增貨幣對」對話框 + 同幣別防呆驗證
    ClickAt $main $c.AddX $c.TopY
    $addFxDlg = Wait-Window "StockTW_AddFxDlg_v1" 4000 -ProcessId $proc.Id
    if ($addFxDlg -eq [IntPtr]::Zero) { throw "FAIL: Add FX dialog did not open on FX tab!" }
    $cbBase = [E2EFull.U32]::GetDlgItem($addFxDlg, 501)
    $cbQuote = [E2EFull.U32]::GetDlgItem($addFxDlg, 502)
    [void][E2EFull.U32]::SendMessageW($cbBase, 0x014E, [IntPtr]0, [IntPtr]::Zero)  # CB_SETCURSEL 0
    [void][E2EFull.U32]::SendMessageW($cbQuote, 0x014E, [IntPtr]0, [IntPtr]::Zero) # CB_SETCURSEL 0 (same currency)
    [void][E2EFull.U32]::PostMessageW($addFxDlg, 0x0111, [IntPtr]505, [IntPtr]::Zero) # ID_FX_ADD_OK
    Start-Sleep -Milliseconds 150
    $fxHint = GetCtrlText $addFxDlg 504
    if ([string]::IsNullOrWhiteSpace($fxHint)) { throw "FAIL: Same-currency FX did not display inline error hint!" }
    if ([E2EFull.U32]::FindWindowW("StockTW_AddFxDlg_v1", [NullString]::Value) -eq [IntPtr]::Zero) {
        throw "FAIL: Add FX dialog closed despite same-currency error!"
    }
    # 改選不在預設清單中的合法配對 GBP / JPY（COMMON_CURRENCIES 索引 6 與 2），送出確認寫檔並關閉
    [void][E2EFull.U32]::SendMessageW($cbBase, 0x014E, [IntPtr]6, [IntPtr]::Zero)  # CB_SETCURSEL 6 (GBP)
    [void][E2EFull.U32]::SendMessageW($cbQuote, 0x014E, [IntPtr]2, [IntPtr]::Zero) # CB_SETCURSEL 2 (JPY)
    [void][E2EFull.U32]::PostMessageW($addFxDlg, 0x0111, [IntPtr]505, [IntPtr]::Zero) # ID_FX_ADD_OK
    if (-not (Wait-WindowClosed "StockTW_AddFxDlg_v1" 3000 -ProcessId $proc.Id)) {
        throw "FAIL: Add FX dialog did not close after submitting valid pair GBP/JPY!"
    }
    # 驗證 GBP/JPY 確實已寫入清單：重開新增視窗再送出 GBP/JPY 應被擋為重複
    Start-Sleep -Milliseconds 150
    ClickAt $main $c.AddX $c.TopY
    $addFxDup = Wait-Window "StockTW_AddFxDlg_v1" 4000 -ProcessId $proc.Id
    if ($addFxDup -eq [IntPtr]::Zero) { throw "FAIL: Add FX dialog did not reopen to verify GBP/JPY persistence!" }
    $cbBaseDup = [E2EFull.U32]::GetDlgItem($addFxDup, 501)
    $cbQuoteDup = [E2EFull.U32]::GetDlgItem($addFxDup, 502)
    [void][E2EFull.U32]::SendMessageW($cbBaseDup, 0x014E, [IntPtr]6, [IntPtr]::Zero)  # GBP
    [void][E2EFull.U32]::SendMessageW($cbQuoteDup, 0x014E, [IntPtr]2, [IntPtr]::Zero) # JPY
    [void][E2EFull.U32]::PostMessageW($addFxDup, 0x0111, [IntPtr]505, [IntPtr]::Zero) # ID_FX_ADD_OK
    Start-Sleep -Milliseconds 150
    $dupFxHint = GetCtrlText $addFxDup 504
    if ($dupFxHint -notmatch "已在清單|已在列表|already in your list|既に追加") {
        throw "FAIL: Added GBP/JPY was not detected as duplicate on reopen! Hint='$dupFxHint'"
    }
    if ([E2EFull.U32]::FindProcessWindow("StockTW_AddFxDlg_v1", [uint32]$proc.Id) -eq [IntPtr]::Zero) {
        throw "FAIL: Add FX dialog closed despite duplicate GBP/JPY!"
    }
    [void][E2EFull.U32]::PostMessageW($addFxDup, 0x0111, [IntPtr]506, [IntPtr]::Zero) # ID_FX_ADD_CANCEL
    if (-not (Wait-WindowClosed "StockTW_AddFxDlg_v1" 3000 -ProcessId $proc.Id)) {
        throw "FAIL: Add FX duplicate check dialog did not close!"
    }

    # 驗證點擊快速換匯入口列開啟「快速換匯計算機」對話框：輸入 100 並檢查 #604 輸出欄位與 #606 匯率狀態
    $convBarY = $filterY + (& $sc 28)
    ClickAt $main ([int]($c.W / 2)) $convBarY
    $convDlg = Wait-Window "StockTW_FxConverterDlg_v1" 4000 -ProcessId $proc.Id
    if ($convDlg -eq [IntPtr]::Zero) { throw "FAIL: FX Converter dialog did not open!" }
    SetCtrlText $convDlg 601 "100"
    $amt2Text = ""
    $fxcInfo = ""
    for ($i = 0; $i -lt 10; $i++) {
        Start-Sleep -Milliseconds 100
        $amt2Text = (GetCtrlText $convDlg 604).Trim()
        $fxcInfo = (GetCtrlText $convDlg 606).Trim()
        if (-not [string]::IsNullOrWhiteSpace($amt2Text) -or -not [string]::IsNullOrWhiteSpace($fxcInfo)) { break }
    }
    if (-not [string]::IsNullOrWhiteSpace($amt2Text)) {
        if ($amt2Text -notmatch "^\d[\d,]*(\.\d+)?$") {
            throw "FAIL: FX Converter output #604 is not a valid numeric result! Got: '$amt2Text'"
        }
        $numAmt2 = [double]::Parse($amt2Text.Replace(",", ""), [System.Globalization.CultureInfo]::InvariantCulture)
        if ($numAmt2 -le 0) { throw "FAIL: FX Converter output #604 must be > 0, got $numAmt2" }
        if ($fxcInfo -notmatch "1\s+[A-Z]{3}\s*=") {
            throw "FAIL: FX Converter info #606 missing expected spot rate text! Got: '$fxcInfo'"
        }
    } else {
        if ($fxcInfo -notmatch "尚無即時匯率|暂无实时汇率|Live rate unavailable|為替レート未取得") {
            throw "FAIL: FX Converter output #604 empty and #606 did not show rate-unavailable info! Got: '$fxcInfo'"
        }
    }
    [void][E2EFull.U32]::PostMessageW($convDlg, 0x0111, [IntPtr]2, [IntPtr]::Zero) # IDCANCEL
    if (-not (Wait-WindowClosed "StockTW_FxConverterDlg_v1" 3000 -ProcessId $proc.Id)) { throw "FAIL: FX Converter dialog did not close!" }

    # 驗證 FX 右鍵刪除流程（第 4 張卡片 GBP/JPY @ y=314：先選否保留，再選是確認移除）
    $fxDelX = [int]($c.W / 2)
    $fxDelY = & $sc 314
    [void][E2EFull.U32]::PostMessageW($main, 0x0205, [IntPtr]0, (MakeLParam $fxDelX $fxDelY)) # WM_RBUTTONUP
    $fxMenu1 = Wait-Window "#32768" 3000 -ProcessId $proc.Id
    if ($fxMenu1 -eq [IntPtr]::Zero) { throw "FAIL: FX context menu did not open for GBP/JPY!" }
    [void][E2EFull.U32]::PostMessageW($main, 0x0100, [IntPtr]0x28, [IntPtr]::Zero) # VK_DOWN -> Web
    Start-Sleep -Milliseconds 60
    [void][E2EFull.U32]::PostMessageW($main, 0x0100, [IntPtr]0x28, [IntPtr]::Zero) # VK_DOWN -> Delete
    Start-Sleep -Milliseconds 60
    [void][E2EFull.U32]::PostMessageW($main, 0x0100, [IntPtr]0x0D, [IntPtr]::Zero) # VK_RETURN
    $fxDelBoxNo = Wait-Window "StockTW_MsgBoxDlg_v1" 3000 -ProcessId $proc.Id
    if ($fxDelBoxNo -eq [IntPtr]::Zero) {
        [void][E2EFull.U32]::PostMessageW($main, 0x0100, [IntPtr]0x1B, [IntPtr]::Zero)
        throw "FAIL: FX delete confirmation MsgBox did not appear!"
    }
    [void][E2EFull.U32]::PostMessageW($fxDelBoxNo, 0x0111, [IntPtr]7, [IntPtr]::Zero) # IDNO (cancel)
    [void](Wait-WindowClosed "StockTW_MsgBoxDlg_v1" 3000 -ProcessId $proc.Id)
    Start-Sleep -Milliseconds 150

    [void][E2EFull.U32]::PostMessageW($main, 0x0205, [IntPtr]0, (MakeLParam $fxDelX $fxDelY)) # WM_RBUTTONUP again (must still exist)
    $fxMenu2 = Wait-Window "#32768" 3000 -ProcessId $proc.Id
    if ($fxMenu2 -eq [IntPtr]::Zero) { throw "FAIL: GBP/JPY was unexpectedly removed after IDNO!" }
    [void][E2EFull.U32]::PostMessageW($main, 0x0100, [IntPtr]0x28, [IntPtr]::Zero) # VK_DOWN
    Start-Sleep -Milliseconds 60
    [void][E2EFull.U32]::PostMessageW($main, 0x0100, [IntPtr]0x28, [IntPtr]::Zero) # VK_DOWN
    Start-Sleep -Milliseconds 60
    [void][E2EFull.U32]::PostMessageW($main, 0x0100, [IntPtr]0x0D, [IntPtr]::Zero) # VK_RETURN
    $fxDelBoxYes = Wait-Window "StockTW_MsgBoxDlg_v1" 3000 -ProcessId $proc.Id
    if ($fxDelBoxYes -eq [IntPtr]::Zero) {
        [void][E2EFull.U32]::PostMessageW($main, 0x0100, [IntPtr]0x1B, [IntPtr]::Zero)
        throw "FAIL: Second FX delete confirmation MsgBox did not appear!"
    }
    [void][E2EFull.U32]::PostMessageW($fxDelBoxYes, 0x0111, [IntPtr]6, [IntPtr]::Zero) # IDYES (confirm)
    [void](Wait-WindowClosed "StockTW_MsgBoxDlg_v1" 3000 -ProcessId $proc.Id)
    Start-Sleep -Milliseconds 150
    [void][E2EFull.U32]::PostMessageW($main, 0x0205, [IntPtr]0, (MakeLParam $fxDelX $fxDelY)) # Card 3 slot must now be empty
    if ((Wait-Window "#32768" 400 -ProcessId $proc.Id) -ne [IntPtr]::Zero) {
        [void][E2EFull.U32]::PostMessageW($main, 0x0100, [IntPtr]0x1B, [IntPtr]::Zero)
        throw "FAIL: GBP/JPY slot still opened context menu after confirmed deletion!"
    }

    ClickAt $main (& $sc 30) $filterY    # TW tab
    Start-Sleep -Milliseconds 120
    ClickAt $main $c.RefX $c.TopY        # Force refresh
    Start-Sleep -Milliseconds 400
    if ($proc.HasExited -or -not [E2EFull.U32]::IsWindowVisible($main)) {
        throw "FAIL: Main window became invalid after manual refresh!"
    }
    if ([E2EFull.U32]::FindProcessWindow("StockTW_MsgBoxDlg_v1", [uint32]$proc.Id) -ne [IntPtr]::Zero) {
        throw "FAIL: Unexpected warning dialog appeared after manual refresh!"
    }
    Write-Host "[PASS] 8. Filter tabs, FX add/duplicate/converter (#604='$amt2Text')/delete (No/Yes), and manual refresh verified"

    # 8b. 鍵盤導覽 + 個股詳情子視窗（開啟 -> 同檔重複喚醒 -> 刷新週期 5m/10m 切換與 F5 -> 多檔並開與關閉）
    [void][E2EFull.U32]::PostMessageW($main, 0x0100, [IntPtr]0x28, [IntPtr]::Zero) # VK_DOWN -> focus card 0
    Start-Sleep -Milliseconds 120
    [void][E2EFull.U32]::PostMessageW($main, 0x0100, [IntPtr]0x0D, [IntPtr]::Zero) # VK_RETURN -> open detail
    $det1 = Wait-Window "StockTW_DetailWindow_v1" 4000 -ProcessId $proc.Id
    if ($det1 -eq [IntPtr]::Zero) { throw "FAIL: Detail window did not open via Enter key!" }
    Start-Sleep -Milliseconds 200
    # 再次按 Enter 開啟同檔，應喚醒同一視窗（HWND 相同）
    [void][E2EFull.U32]::PostMessageW($main, 0x0100, [IntPtr]0x0D, [IntPtr]::Zero)
    Start-Sleep -Milliseconds 250
    $det2 = [E2EFull.U32]::FindWindowW("StockTW_DetailWindow_v1", [NullString]::Value)
    if ($det2 -ne $det1) { throw "FAIL: Re-opening same stock created a different detail window!" }
    $det1Title = GetWindowTitle $det1

    # 驗證詳情視窗刷新週期膠囊切換（5m -> 10m）與 F5 手動刷新
    $drc = New-Object E2EFull.U32+RECT
    [void][E2EFull.U32]::GetClientRect($det1, [ref]$drc)
    $ddpi = [Math]::Max(96, [int][E2EFull.U32]::GetDpiForWindow($det1))
    $dsc = { param($px) [int][Math]::Round($px * $ddpi / 96.0) }
    $dw = $drc.Right - $drc.Left
    $x10m = $dw - (& $dsc 136)
    $x5m = $dw - (& $dsc 176)
    $detBtnY = & $dsc 25
    $detPillY = & $dsc 15
    ClickAt $det1 $x5m $detBtnY
    Start-Sleep -Milliseconds 150
    $dhdc = [E2EFull.U32]::GetDC($det1)
    $p5 = [E2EFull.U32]::GetPixel($dhdc, $x5m, $detPillY)
    [void][E2EFull.U32]::ReleaseDC($det1, $dhdc)
    $r5 = $p5 -band 0xFF; $b5 = ($p5 -shr 16) -band 0xFF
    if ($b5 -le 180 -or $r5 -ge 80) {
        throw "FAIL: Clicking 5m interval pill did not activate blue highlight! RGB=($r5,$b5)"
    }
    ClickAt $det1 $x10m $detBtnY
    Start-Sleep -Milliseconds 150
    $dhdc = [E2EFull.U32]::GetDC($det1)
    $p10 = [E2EFull.U32]::GetPixel($dhdc, $x10m, $detPillY)
    $p5After = [E2EFull.U32]::GetPixel($dhdc, $x5m, $detPillY)
    [void][E2EFull.U32]::ReleaseDC($det1, $dhdc)
    $r10 = $p10 -band 0xFF; $b10 = ($p10 -shr 16) -band 0xFF
    $r5a = $p5After -band 0xFF; $b5a = ($p5After -shr 16) -band 0xFF
    if ($b10 -le 180 -or $r10 -ge 80 -or ($b5a -gt 180 -and $r5a -lt 80)) {
        throw "FAIL: Clicking 10m interval pill did not transfer active highlight from 5m!"
    }
    [void][E2EFull.U32]::PostMessageW($det1, 0x0100, [IntPtr]0x74, [IntPtr]::Zero) # VK_F5
    Start-Sleep -Milliseconds 150

    # 開啟第 2、3 檔不同個股詳情視窗（驗證多開不同 HWND 與標題，並關閉多開視窗回到卡片 0）
    [void][E2EFull.U32]::PostMessageW($main, 0x0100, [IntPtr]0x28, [IntPtr]::Zero) # VK_DOWN -> card 1
    Start-Sleep -Milliseconds 100
    [void][E2EFull.U32]::PostMessageW($main, 0x0100, [IntPtr]0x0D, [IntPtr]::Zero) # VK_RETURN
    Start-Sleep -Milliseconds 200
    [void][E2EFull.U32]::PostMessageW($main, 0x0100, [IntPtr]0x28, [IntPtr]::Zero) # VK_DOWN -> card 2
    Start-Sleep -Milliseconds 100
    [void][E2EFull.U32]::PostMessageW($main, 0x0100, [IntPtr]0x0D, [IntPtr]::Zero) # VK_RETURN
    $detWindows = @()
    for ($i = 0; $i -lt 20; $i++) {
        $detWindows = [E2EFull.U32]::FindAllProcessWindows("StockTW_DetailWindow_v1", [uint32]$proc.Id)
        if ($detWindows.Count -eq 3) { break }
        Start-Sleep -Milliseconds 100
    }
    if ($detWindows.Count -ne 3) {
        throw "FAIL: Expected 3 distinct Detail windows open concurrently, got $($detWindows.Count)"
    }
    $detTitles = @($detWindows | ForEach-Object { GetWindowTitle $_ } | Select-Object -Unique)
    if ($detTitles.Count -ne 3) {
        throw "FAIL: Expected 3 distinct Detail window titles, got: $($detTitles -join ', ')"
    }
    foreach ($dh in $detWindows) {
        if ($dh -ne $det1) {
            [void][E2EFull.U32]::PostMessageW($dh, 0x0100, [IntPtr]0x1B, [IntPtr]::Zero) # VK_ESCAPE
        }
    }
    $remDet = 3
    for ($i = 0; $i -lt 25; $i++) {
        $remDet = ([E2EFull.U32]::FindAllProcessWindows("StockTW_DetailWindow_v1", [uint32]$proc.Id)).Count
        if ($remDet -eq 1) { break }
        Start-Sleep -Milliseconds 100
    }
    if ($remDet -ne 1) { throw "FAIL: Extra detail windows did not close cleanly (remaining=$remDet)!" }
    [void][E2EFull.U32]::PostMessageW($main, 0x0100, [IntPtr]0x26, [IntPtr]::Zero) # VK_UP -> card 1
    Start-Sleep -Milliseconds 80
    [void][E2EFull.U32]::PostMessageW($main, 0x0100, [IntPtr]0x26, [IntPtr]::Zero) # VK_UP -> card 0
    Start-Sleep -Milliseconds 100
    Write-Host "[PASS] 8b. Detail window single-wake, 5m/10m interval switch, F5, and 3-window multi-open verified ('$det1Title')"

    # 8b-sync. 詳情子視窗內編輯持股同步主視窗 ＋ 同檔跨視窗編輯互斥
    [void][E2EFull.U32]::PostMessageW($det1, 0x0100, [IntPtr]0x45, [IntPtr]::Zero) # VK_E -> EditPosDlg from detail
    $epDet = Wait-Window "StockTW_EditPosDlg_v2" 4000 -ProcessId $proc.Id
    if ($epDet -eq [IntPtr]::Zero) { throw "FAIL: Edit Position dialog did not open from Detail window!" }
    # 對主視窗同檔送出 VK_E 嘗試再開第二個編輯框，應受互斥保護而維持僅 1 窗且 HWND 相同
    [void][E2EFull.U32]::PostMessageW($main, 0x0100, [IntPtr]0x45, [IntPtr]::Zero) # VK_E
    Start-Sleep -Milliseconds 200
    $epList = [E2EFull.U32]::FindAllProcessWindows("StockTW_EditPosDlg_v2", [uint32]$proc.Id)
    if ($epList.Count -ne 1 -or $epList[0] -ne $epDet) {
        throw "FAIL: Cross-window same-stock edit mutual exclusion failed! Count=$($epList.Count)"
    }
    SetCtrlText $epDet 101 "600"
    SetCtrlText $epDet 102 "850"
    Start-Sleep -Milliseconds 120
    [void][E2EFull.U32]::PostMessageW($epDet, 0x0111, [IntPtr]1, [IntPtr]::Zero) # IDOK
    if (-not (Wait-WindowClosed "StockTW_EditPosDlg_v2" 3000 -ProcessId $proc.Id)) { throw "FAIL: Detail Edit Position dialog did not close on IDOK!" }
    [void][E2EFull.U32]::PostMessageW($det1, 0x0100, [IntPtr]0x1B, [IntPtr]::Zero) # VK_ESCAPE
    if (-not (Wait-WindowClosed "StockTW_DetailWindow_v1" 3000 -ProcessId $proc.Id)) { throw "FAIL: Detail window did not close on Esc!" }
    Start-Sleep -Milliseconds 150
    [void][E2EFull.U32]::PostMessageW($main, 0x0100, [IntPtr]0x45, [IntPtr]::Zero) # VK_E
    $epSyncVerify = Wait-Window "StockTW_EditPosDlg_v2" 4000 -ProcessId $proc.Id
    if ($epSyncVerify -eq [IntPtr]::Zero) { throw "FAIL: Main Edit Position dialog did not open after detail sync!" }
    $syncShares = (GetCtrlText $epSyncVerify 101).Trim()
    $syncCost = GetCtrlText $epSyncVerify 102
    if ($syncShares -ne "600" -or $syncCost -notmatch "850") {
        throw "FAIL: Detail position edit did not sync to main window! Expected 600 @ 850, got shares='$syncShares', cost='$syncCost'"
    }
    [void][E2EFull.U32]::PostMessageW($epSyncVerify, 0x0111, [IntPtr]2, [IntPtr]::Zero) # IDCANCEL
    if (-not (Wait-WindowClosed "StockTW_EditPosDlg_v2" 3000 -ProcessId $proc.Id)) { throw "FAIL: Sync verification Edit Position dialog did not close!" }
    Write-Host "[PASS] 8b-sync. Detail-window edit mutex, save sync (600 @ 850) to main, & Esc close verified"

    # 8b2. 跨分頁大盤開關排列組合（美股關閉 -> 切台股 -> 台股開啟 -> 點大盤開唯讀走勢視窗 -> 浮動模式切換組別）
    $idxToggleX = $c.W - (& $sc 24)
    ClickAt $main (& $sc 80) $filterY    # 切到美股分頁
    Start-Sleep -Milliseconds 200
    ClickAt $main $idxToggleX $filterY   # 在美股分頁關閉大盤
    Start-Sleep -Milliseconds 250
    ClickAt $main (& $sc 30) $filterY    # 切回台股分頁（大盤目前關閉）
    Start-Sleep -Milliseconds 250
    ClickAt $main $idxToggleX $filterY   # 在台股分頁重新開啟大盤（驗證跨頁不卡死並即時補抓）
    Start-Sleep -Milliseconds 600
    $idxCardY = $filterY + (& $sc 34)
    ClickAt $main (& $sc 80) $idxCardY
    $idxDet = Wait-Window "StockTW_DetailWindow_v1" 4000 -ProcessId $proc.Id
    if ($idxDet -eq [IntPtr]::Zero) { throw "FAIL: Market index detail window did not open!" }
    Start-Sleep -Milliseconds 150
    [void][E2EFull.U32]::PostMessageW($idxDet, 0x0100, [IntPtr]0x45, [IntPtr]::Zero) # VK_E must be ignored on index
    Start-Sleep -Milliseconds 200
    if ([E2EFull.U32]::FindWindowW("StockTW_EditPosDlg_v2", [NullString]::Value) -ne [IntPtr]::Zero) {
        throw "FAIL: Edit Position dialog opened on read-only market index!"
    }
    [void][E2EFull.U32]::PostMessageW($idxDet, 0x0100, [IntPtr]0x1B, [IntPtr]::Zero) # VK_ESCAPE
    if (-not (Wait-WindowClosed "StockTW_DetailWindow_v1" 3000 -ProcessId $proc.Id)) { throw "FAIL: Index detail window did not close on Esc!" }
    # 切到美股分頁點擊大盤格確認同樣可開啟唯讀走勢視窗
    ClickAt $main (& $sc 80) $filterY
    Start-Sleep -Milliseconds 400
    ClickAt $main (& $sc 80) $idxCardY
    $usIdxDet = Wait-Window "StockTW_DetailWindow_v1" 4000 -ProcessId $proc.Id
    if ($usIdxDet -eq [IntPtr]::Zero) { throw "FAIL: US Market index detail window did not open!" }
    [void][E2EFull.U32]::PostMessageW($usIdxDet, 0x0100, [IntPtr]0x1B, [IntPtr]::Zero)
    if (-not (Wait-WindowClosed "StockTW_DetailWindow_v1" 3000 -ProcessId $proc.Id)) { throw "FAIL: US Index detail window did not close on Esc!" }
    ClickAt $main (& $sc 30) $filterY    # 切回台股分頁供後續 8c 測試
    Start-Sleep -Milliseconds 200
    [void][E2EFull.U32]::PostMessageW($main, 0x0100, [IntPtr]0x28, [IntPtr]::Zero) # VK_DOWN -> 恢復卡片 0 鍵盤焦點
    Start-Sleep -Milliseconds 120
    Write-Host "[PASS] 8b2. Cross-tab index toggle (US OFF -> TW ON -> TW/US read-only index charts) verified"

    # 8c. 未儲存變更提示（Dirty Guard 先按否保留再按是捨棄）與鍵盤刪除確認（取消保留 -> 確認刪除）
    [void][E2EFull.U32]::PostMessageW($main, 0x0100, [IntPtr]0x45, [IntPtr]::Zero) # VK_E -> Edit Position
    $epDirty = Wait-Window "StockTW_EditPosDlg_v2" 4000 -ProcessId $proc.Id
    if ($epDirty -eq [IntPtr]::Zero) { throw "FAIL: Edit Position did not open via E key!" }
    SetCtrlText $epDirty 101 "777"
    Start-Sleep -Milliseconds 120
    [void][E2EFull.U32]::PostMessageW($epDirty, 0x0111, [IntPtr]2, [IntPtr]::Zero) # IDCANCEL -> dirty guard
    $dirtyBoxNo = Wait-Window "StockTW_MsgBoxDlg_v1" 3000 -ProcessId $proc.Id
    if ($dirtyBoxNo -eq [IntPtr]::Zero) { throw "FAIL: Unsaved changes confirmation MsgBox did not appear!" }
    [void][E2EFull.U32]::PostMessageW($dirtyBoxNo, 0x0111, [IntPtr]7, [IntPtr]::Zero) # IDNO (keep editing)
    [void](Wait-WindowClosed "StockTW_MsgBoxDlg_v1" 3000 -ProcessId $proc.Id)
    Start-Sleep -Milliseconds 120
    if ([E2EFull.U32]::FindProcessWindow("StockTW_EditPosDlg_v2", [uint32]$proc.Id) -ne $epDirty) {
        throw "FAIL: Edit Position closed despite clicking IDNO on dirty guard!"
    }
    if ((GetCtrlText $epDirty 101).Trim() -ne "777") {
        throw "FAIL: Edit Position lost '777' text after clicking IDNO on dirty guard!"
    }
    [void][E2EFull.U32]::PostMessageW($epDirty, 0x0111, [IntPtr]2, [IntPtr]::Zero) # IDCANCEL -> dirty guard again
    $dirtyBox = Wait-Window "StockTW_MsgBoxDlg_v1" 3000 -ProcessId $proc.Id
    if ($dirtyBox -eq [IntPtr]::Zero) { throw "FAIL: Second unsaved changes confirmation MsgBox did not appear!" }
    [void][E2EFull.U32]::PostMessageW($dirtyBox, 0x0111, [IntPtr]6, [IntPtr]::Zero) # IDYES (discard)
    [void](Wait-WindowClosed "StockTW_MsgBoxDlg_v1" 3000 -ProcessId $proc.Id)
    if (-not (Wait-WindowClosed "StockTW_EditPosDlg_v2" 3000 -ProcessId $proc.Id)) { throw "FAIL: Edit Position did not close after discarding!" }
    # 鍵盤 Delete -> 先選「否」取消刪除，再選「是」確認刪除
    [void][E2EFull.U32]::PostMessageW($main, 0x0100, [IntPtr]0x2E, [IntPtr]::Zero) # VK_DELETE
    $delBox1 = Wait-Window "StockTW_MsgBoxDlg_v1" 3000 -ProcessId $proc.Id
    if ($delBox1 -eq [IntPtr]::Zero) { throw "FAIL: Delete confirmation MsgBox did not appear!" }
    [void][E2EFull.U32]::PostMessageW($delBox1, 0x0111, [IntPtr]7, [IntPtr]::Zero) # IDNO (cancel)
    [void](Wait-WindowClosed "StockTW_MsgBoxDlg_v1" 3000 -ProcessId $proc.Id)
    [void][E2EFull.U32]::PostMessageW($main, 0x0100, [IntPtr]0x2E, [IntPtr]::Zero) # VK_DELETE again
    $delBox2 = Wait-Window "StockTW_MsgBoxDlg_v1" 3000 -ProcessId $proc.Id
    if ($delBox2 -eq [IntPtr]::Zero) { throw "FAIL: Second delete confirmation MsgBox did not appear!" }
    [void][E2EFull.U32]::PostMessageW($delBox2, 0x0111, [IntPtr]6, [IntPtr]::Zero) # IDYES (confirm)
    [void](Wait-WindowClosed "StockTW_MsgBoxDlg_v1" 3000 -ProcessId $proc.Id)
    # 刪除落盤確認：原第 0 筆卡片 (2330) 已移除，按 VK_DOWN + VK_RETURN 應改開啟新的第 0 筆卡片 (0050)
    Start-Sleep -Milliseconds 200
    [void][E2EFull.U32]::PostMessageW($main, 0x0100, [IntPtr]0x28, [IntPtr]::Zero) # VK_DOWN
    Start-Sleep -Milliseconds 120
    [void][E2EFull.U32]::PostMessageW($main, 0x0100, [IntPtr]0x0D, [IntPtr]::Zero) # VK_RETURN
    $detAfterDel = Wait-Window "StockTW_DetailWindow_v1" 4000 -ProcessId $proc.Id
    if ($detAfterDel -eq [IntPtr]::Zero) {
        throw "FAIL: Detail window did not open for remaining card 0 after VK_DELETE!"
    }
    $afterTitle = GetWindowTitle $detAfterDel
    if ($afterTitle -eq $det1Title -or $afterTitle -match "\b2330\b") {
        throw "FAIL: Deleted stock still opened at card 0 after VK_DELETE! Title: '$afterTitle'"
    }
    if ($afterTitle -notmatch "\b0050\b") {
        throw "FAIL: Expected remaining card 0 detail title to contain 0050 after deleting 2330! Title: '$afterTitle'"
    }
    [void][E2EFull.U32]::PostMessageW($detAfterDel, 0x0100, [IntPtr]0x1B, [IntPtr]::Zero) # VK_ESCAPE
    if (-not (Wait-WindowClosed "StockTW_DetailWindow_v1" 3000 -ProcessId $proc.Id)) {
        throw "FAIL: Detail window after delete did not close on Esc!"
    }
    Write-Host "[PASS] 8c. Dirty-guard confirm & keyboard Delete (cancel + confirm + removal verified)"

    # 9. 驗證 DPAPI 加密檔案（檔頭為 SSTK\x01 且不含明文 2454）與低記憶體
    $pInfo = Get-Process -Id $proc.Id
    $privMb = [math]::Round($pInfo.PrivateMemorySize64 / 1MB, 2)
    $wsMb = [math]::Round($pInfo.WorkingSet64 / 1MB, 2)
    if ($privMb -gt 20) { throw "FAIL: Private memory too high (${privMb} MB)" }

    [void][E2EFull.U32]::PostMessageW($main, 0x0010, [IntPtr]::Zero, [IntPtr]::Zero) # WM_CLOSE
    if (-not $proc.WaitForExit(4000)) { throw "FAIL: Main process did not exit cleanly!" }

    $rawBytes = [System.IO.File]::ReadAllBytes($cfgPath)
    $headerOk = ($rawBytes[0] -eq 0x53 -and $rawBytes[1] -eq 0x53 -and $rawBytes[2] -eq 0x54 -and $rawBytes[3] -eq 0x4B -and $rawBytes[4] -eq 0x01)
    $textLossy = [System.Text.Encoding]::ASCII.GetString($rawBytes)
    if (-not $headerOk -or $textLossy.Contains("2454")) { throw "FAIL: config.dat encryption check failed!" }
    Write-Host "[PASS] 9. DPAPI encryption verified (no plaintext leak) & Memory: Private=${privMb} MB, WS=${wsMb} MB"

    # 10. 重啟驗證 DWM 隱形邊框負座標 (-7, 180) 位置記憶與狀態延續（高度取安全值避免低解析度螢幕裁切）
    $proc = Start-Process $exe -PassThru
    $main2 = Wait-Window "StockTW_MainWindow_v2" 5000 -ProcessId $proc.Id
    if ($main2 -eq [IntPtr]::Zero) { throw "FAIL: Relaunch failed!" }
    Start-Sleep -Milliseconds 300
    $dpi2 = [Math]::Max(96, [int][E2EFull.U32]::GetDpiForWindow($main2))
    $sc2 = { param($px) [int][Math]::Round($px * $dpi2 / 96.0) }
    [void][E2EFull.U32]::MoveWindow($main2, -7, 180, (& $sc2 360), (& $sc2 420), $true)
    Start-Sleep -Milliseconds 300
    [void][E2EFull.U32]::PostMessageW($main2, 0x0010, [IntPtr]::Zero, [IntPtr]::Zero)
    if (-not $proc.WaitForExit(4000)) { throw "FAIL: Second exit failed!" }

    $proc = Start-Process $exe -PassThru
    $main3 = Wait-Window "StockTW_MainWindow_v2" 5000 -ProcessId $proc.Id
    if ($main3 -eq [IntPtr]::Zero) { throw "FAIL: Third launch failed!" }
    Start-Sleep -Milliseconds 300
    $r3 = New-Object E2EFull.U32+RECT
    [void][E2EFull.U32]::GetWindowRect($main3, [ref]$r3)
    if ([Math]::Abs($r3.Left - (-7)) -gt 4 -or [Math]::Abs($r3.Top - 180) -gt 4) {
        throw "FAIL: DWM negative window position not restored! Expected ~(-7,180), got ($($r3.Left),$($r3.Top))"
    }
    # 驗證單一執行個體：先將主視窗最小化，重複開啟應自動 SW_RESTORE 喚醒原視窗並結束第二個行程
    [void][E2EFull.U32]::ShowWindow($main3, 6) # SW_MINIMIZE
    Start-Sleep -Milliseconds 300
    if (-not [E2EFull.U32]::IsIconic($main3)) {
        throw "FAIL: Main window did not minimize before single-instance wake-up check!"
    }
    $dup = Start-Process $exe -PassThru
    if (-not $dup.WaitForExit(3000) -or $dup.ExitCode -ne 0) {
        if (-not $dup.HasExited) { Stop-Process -Id $dup.Id -Force -ErrorAction SilentlyContinue }
        throw "FAIL: Second instance did not exit cleanly (Single-instance check failed)!"
    }
    $restoredFromIconic = $false
    for ($i = 0; $i -lt 20; $i++) {
        if (-not [E2EFull.U32]::IsIconic($main3)) { $restoredFromIconic = $true; break }
        Start-Sleep -Milliseconds 100
    }
    if (-not $restoredFromIconic) {
        throw "FAIL: Second instance did not wake/restore minimized main window via SW_RESTORE!"
    }
    [void][E2EFull.U32]::PostMessageW($main3, 0x0010, [IntPtr]::Zero, [IntPtr]::Zero)
    if (-not $proc.WaitForExit(4000)) { throw "FAIL: Third exit failed!" }
    Write-Host "[PASS] 10. Restart, DWM negative window position & single-instance SW_RESTORE wake-up verified (($($r3.Left),$($r3.Top)), ExitCode=$($proc.ExitCode))"

    # 11. 驗證 Microsoft Store 模擬模式 (STOCK_TW_FORCE_STORE=1) 的「關於」介面與作者的話/FAQ
    $prevForceStore = $env:STOCK_TW_FORCE_STORE
    $env:STOCK_TW_FORCE_STORE = "1"
    try {
        $proc = Start-Process $exe -PassThru
    } finally {
        if ($null -eq $prevForceStore) {
            Remove-Item Env:STOCK_TW_FORCE_STORE -ErrorAction SilentlyContinue
        } else {
            $env:STOCK_TW_FORCE_STORE = $prevForceStore
        }
    }
    $main4 = Wait-Window "StockTW_MainWindow_v2" 5000 -ProcessId $proc.Id
    if ($main4 -eq [IntPtr]::Zero) { throw "FAIL: Store-simulated launch failed!" }
    Start-Sleep -Milliseconds 300
    $c4 = GetTopBarCoords $main4
    ClickAt $main4 $c4.SetX $c4.TopY
    $setDlg4 = Wait-Window "StockTW_SettingsDlg_v2" 4000 -ProcessId $proc.Id
    if ($setDlg4 -eq [IntPtr]::Zero) { throw "FAIL: Settings dialog did not open in Store mode!" }
    [void][E2EFull.U32]::PostMessageW($setDlg4, 0x0111, [IntPtr]323, [IntPtr]::Zero) # ID_SET_TAB_ABOUT
    Start-Sleep -Milliseconds 150

    $hCheckStore = [E2EFull.U32]::GetDlgItem($setDlg4, 310)
    $hDlStore = [E2EFull.U32]::GetDlgItem($setDlg4, 312)
    $hWebStore = [E2EFull.U32]::GetDlgItem($setDlg4, 328)
    $storeNote = GetCtrlText $setDlg4 311
    $authorBody = GetCtrlText $setDlg4 325
    $faqBody = GetCtrlText $setDlg4 327
    if (-not [E2EFull.U32]::IsWindowVisible($hCheckStore)) { throw "FAIL: Store Check Update button should be visible!" }
    if (-not [E2EFull.U32]::IsWindowVisible($hWebStore)) { throw "FAIL: Store Go-to-Website button should be visible!" }
    if ($hDlStore -ne [IntPtr]::Zero -and [E2EFull.U32]::IsWindowVisible($hDlStore)) {
        throw "FAIL: GitHub Download button should not exist/be visible in Store mode!"
    }
    if ($storeNote -notmatch "Microsoft Store") { throw "FAIL: Store status note mismatch! Got: '$storeNote'" }
    if ([string]::IsNullOrWhiteSpace($authorBody) -or $faqBody -notmatch "Microsoft Store") {
        throw "FAIL: Author note or FAQ body missing expected content!"
    }

    [void][E2EFull.U32]::PostMessageW($setDlg4, 0x0111, [IntPtr]314, [IntPtr]::Zero) # ID_SET_CANCEL
    [void](Wait-WindowClosed "StockTW_SettingsDlg_v2" 3000 -ProcessId $proc.Id)
    # 關閉 Store 模擬行程，避免跨步驟污染後續一般模式驗證
    [void][E2EFull.U32]::PostMessageW($main4, 0x0010, [IntPtr]::Zero, [IntPtr]::Zero) # WM_CLOSE
    if (-not $proc.WaitForExit(4000)) { throw "FAIL: Store-mode process did not exit cleanly!" }
    Write-Host "[PASS] 11. Store-mode UI, single Check Update button, Author Note & FAQ verified"

    # 12. 交易式存檔回滾（一般模式）：將 config.dat 設為唯讀，儲存設定與編輯持股皆應跳出警示、保持開啟且回滾狀態
    $proc = Start-Process $exe -PassThru
    $main4b = Wait-Window "StockTW_MainWindow_v2" 5000 -ProcessId $proc.Id
    if ($main4b -eq [IntPtr]::Zero) { throw "FAIL: Normal-mode relaunch for Step 12 failed!" }
    Start-Sleep -Milliseconds 300
    $c4b = GetTopBarCoords $main4b
    $cfgItem = Get-Item $cfgPath
    $cfgItem.IsReadOnly = $true
    try {
        ClickAt $main4b $c4b.SetX $c4b.TopY
        $setRo = Wait-Window "StockTW_SettingsDlg_v2" 4000 -ProcessId $proc.Id
        if ($setRo -eq [IntPtr]::Zero) { throw "FAIL: Settings dialog did not open for readonly test!" }
        [void][E2EFull.U32]::PostMessageW($setRo, 0x0111, [IntPtr]313, [IntPtr]::Zero) # ID_SET_SAVE
        $saveErrBox = Wait-Window "StockTW_MsgBoxDlg_v1" 4000 -ProcessId $proc.Id
        if ($saveErrBox -eq [IntPtr]::Zero) { throw "FAIL: Save-failed alert MsgBox did not appear on read-only config!" }
        [void][E2EFull.U32]::PostMessageW($saveErrBox, 0x0111, [IntPtr]1, [IntPtr]::Zero) # IDOK
        [void](Wait-WindowClosed "StockTW_MsgBoxDlg_v1" 3000 -ProcessId $proc.Id)
        if ([E2EFull.U32]::FindWindowW("StockTW_SettingsDlg_v2", [NullString]::Value) -eq [IntPtr]::Zero) {
            throw "FAIL: Settings dialog closed despite save failure!"
        }
        [void][E2EFull.U32]::PostMessageW($setRo, 0x0111, [IntPtr]314, [IntPtr]::Zero) # ID_SET_CANCEL
        [void](Wait-WindowClosed "StockTW_SettingsDlg_v2" 3000 -ProcessId $proc.Id)

        # EditPos 唯讀寫入失敗保護與回滾驗證
        [void][E2EFull.U32]::PostMessageW($main4b, 0x0100, [IntPtr]0x28, [IntPtr]::Zero) # VK_DOWN -> card 0
        Start-Sleep -Milliseconds 100
        [void][E2EFull.U32]::PostMessageW($main4b, 0x0100, [IntPtr]0x45, [IntPtr]::Zero) # VK_E
        $epRo = Wait-Window "StockTW_EditPosDlg_v2" 4000 -ProcessId $proc.Id
        if ($epRo -eq [IntPtr]::Zero) { throw "FAIL: Edit Position dialog did not open for readonly test!" }
        $origSharesRo = (GetCtrlText $epRo 101).Trim()
        SetCtrlText $epRo 101 "999"
        SetCtrlText $epRo 102 "888"
        [void][E2EFull.U32]::PostMessageW($epRo, 0x0111, [IntPtr]104, [IntPtr]::Zero) # ID_EP_SAVE
        $epErrBox = Wait-Window "StockTW_MsgBoxDlg_v1" 4000 -ProcessId $proc.Id
        if ($epErrBox -eq [IntPtr]::Zero) { throw "FAIL: Edit Position save-failed alert MsgBox did not appear on read-only config!" }
        [void][E2EFull.U32]::PostMessageW($epErrBox, 0x0111, [IntPtr]1, [IntPtr]::Zero) # IDOK
        [void](Wait-WindowClosed "StockTW_MsgBoxDlg_v1" 3000 -ProcessId $proc.Id)
        Start-Sleep -Milliseconds 120
        if ([E2EFull.U32]::FindProcessWindow("StockTW_EditPosDlg_v2", [uint32]$proc.Id) -ne $epRo) {
            throw "FAIL: Edit Position dialog closed despite read-only save failure!"
        }
        if ((GetCtrlText $epRo 101).Trim() -ne "999" -or (GetCtrlText $epRo 102).Trim() -ne "888") {
            throw "FAIL: Edit Position lost typed values after read-only save failure!"
        }
        [void][E2EFull.U32]::PostMessageW($epRo, 0x0111, [IntPtr]2, [IntPtr]::Zero) # IDCANCEL -> dirty guard
        $epRoDisc = Wait-Window "StockTW_MsgBoxDlg_v1" 3000 -ProcessId $proc.Id
        if ($epRoDisc -eq [IntPtr]::Zero) { throw "FAIL: Dirty guard did not appear after read-only EditPos cancel!" }
        [void][E2EFull.U32]::PostMessageW($epRoDisc, 0x0111, [IntPtr]6, [IntPtr]::Zero) # IDYES (discard)
        [void](Wait-WindowClosed "StockTW_MsgBoxDlg_v1" 3000 -ProcessId $proc.Id)
        if (-not (Wait-WindowClosed "StockTW_EditPosDlg_v2" 3000 -ProcessId $proc.Id)) {
            throw "FAIL: Read-only Edit Position dialog did not close on discard!"
        }
        [void][E2EFull.U32]::PostMessageW($main4b, 0x0100, [IntPtr]0x45, [IntPtr]::Zero) # VK_E -> verify rollback
        $epRoCheck = Wait-Window "StockTW_EditPosDlg_v2" 4000 -ProcessId $proc.Id
        if ($epRoCheck -eq [IntPtr]::Zero) { throw "FAIL: Edit Position did not reopen to verify rollback!" }
        if ((GetCtrlText $epRoCheck 101).Trim() -ne $origSharesRo) {
            throw "FAIL: Watchlist position was not rolled back on read-only save failure! Expected '$origSharesRo'"
        }
        [void][E2EFull.U32]::PostMessageW($epRoCheck, 0x0111, [IntPtr]2, [IntPtr]::Zero) # IDCANCEL
        [void](Wait-WindowClosed "StockTW_EditPosDlg_v2" 3000 -ProcessId $proc.Id)
    } finally {
        if (Test-Path $cfgPath) { (Get-Item $cfgPath).IsReadOnly = $false }
    }
    Write-Host "[PASS] 12. Transactional save failure alert, dialog preservation & rollback verified (Settings + EditPos) on read-only config.dat"

    # 13. 浮動模式獨立視窗位置記憶與透明度驗證（切換至浮動 -> 驗證 75% alpha=191 -> 移動至 (320, 220) -> ✕ 關閉 -> 重啟驗證仍為浮動與座標 -> 切回標準驗證 (-7, 180) 未被覆蓋）
    ClickAt $main4b $c4b.FloatX $c4b.TopY
    Start-Sleep -Milliseconds 350
    $cFloat = GetTopBarCoords $main4b
    if (-not $cFloat.Floating) { throw "FAIL: Did not switch to Floating mode for Step 13!" }
    $floatAlphaSet = Get-WindowAlpha $main4b
    if ($floatAlphaSet -ne 191) {
        throw "FAIL: Expected 75% opacity alpha=191 in Floating mode, got $floatAlphaSet"
    }
    [void][E2EFull.U32]::MoveWindow($main4b, 320, 220, $cFloat.W, $cFloat.H, $true)
    Start-Sleep -Milliseconds 250
    $cFloat = GetTopBarCoords $main4b
    if ($cFloat.CloseX -le 0) { throw "FAIL: Floating CloseApp (✕) coordinate unavailable!" }
    ClickAt $main4b $cFloat.CloseX $cFloat.TopY # 點擊浮動右上角 ✕ (HitTarget::CloseApp -> WM_CLOSE)
    if (-not $proc.WaitForExit(4000)) { throw "FAIL: Floating mode exit via ✕ button failed!" }

    $proc = Start-Process $exe -PassThru
    $main5 = Wait-Window "StockTW_MainWindow_v2" 5000 -ProcessId $proc.Id
    if ($main5 -eq [IntPtr]::Zero) { throw "FAIL: Floating relaunch failed!" }
    Start-Sleep -Milliseconds 300
    $cFloat2 = GetTopBarCoords $main5
    $rFloat = New-Object E2EFull.U32+RECT
    [void][E2EFull.U32]::GetWindowRect($main5, [ref]$rFloat)
    if (-not $cFloat2.Floating) { throw "FAIL: Floating mode was not persisted across restart!" }
    if ([Math]::Abs($rFloat.Left - 320) -gt 4 -or [Math]::Abs($rFloat.Top - 220) -gt 4) {
        throw "FAIL: Floating position not restored! Expected ~(320,220), got ($($rFloat.Left),$($rFloat.Top))"
    }
    $floatAlphaRestart = Get-WindowAlpha $main5
    if ($floatAlphaRestart -ne 191) {
        throw "FAIL: Floating 75% opacity alpha=191 did not persist after restart, got $floatAlphaRestart"
    }
    # 切回標準模式並交叉驗證標準模式記憶座標仍為 (-7, 180)（未被浮動模式覆蓋）且恢復完全不透明
    ClickAt $main5 $cFloat2.StdX $cFloat2.TopY
    Start-Sleep -Milliseconds 400
    $cStdBack = GetTopBarCoords $main5
    if ($cStdBack.Floating) { throw "FAIL: Could not toggle back to Standard mode after Floating restart!" }
    $rStdBack = New-Object E2EFull.U32+RECT
    [void][E2EFull.U32]::GetWindowRect($main5, [ref]$rStdBack)
    if ([Math]::Abs($rStdBack.Left - (-7)) -gt 4 -or [Math]::Abs($rStdBack.Top - 180) -gt 4) {
        throw "FAIL: Standard window position overwritten by Floating mode! Expected ~(-7,180), got ($($rStdBack.Left),$($rStdBack.Top))"
    }
    $stdAlphaBack = Get-WindowAlpha $main5
    if ($stdAlphaBack -ne 255) {
        throw "FAIL: Standard mode alpha should be 255 after toggling back from Floating, got $stdAlphaBack"
    }
    Write-Host "[PASS] 13. Floating mode ✕ close, 75% opacity (alpha=$floatAlphaRestart), & independent Std/Floating position memory verified (Float=($($rFloat.Left),$($rFloat.Top)), Std=($($rStdBack.Left),$($rStdBack.Top)))"

    # 14. 休眠喚醒 (WM_POWERBROADCAST)、螢幕變更 (WM_DISPLAYCHANGE) Off-Screen 拉回、置頂恢復與單一執行個體喚醒模態對話框
    $r14 = New-Object E2EFull.U32+RECT
    [void][E2EFull.U32]::GetWindowRect($main5, [ref]$r14)
    $w14 = $r14.Right - $r14.Left
    $h14 = $r14.Bottom - $r14.Top
    # 確保已啟用置頂，再故意撤除 WS_EX_TOPMOST 模擬喚醒後系統重置 Z-order
    if (([E2EFull.U32]::GetWindowLongW($main5, -20) -band 0x8) -eq 0) {
        ClickAt $main5 $cStdBack.PinX $cStdBack.TopY
        Start-Sleep -Milliseconds 250
    }
    if (([E2EFull.U32]::GetWindowLongW($main5, -20) -band 0x8) -eq 0) {
        throw "FAIL: Could not enable Always-on-top before Step 14!"
    }
    [void][E2EFull.U32]::SetWindowPos($main5, [IntPtr](-2), 0, 0, 0, 0, 0x0013) # HWND_NOTOPMOST | SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE
    if (([E2EFull.U32]::GetWindowLongW($main5, -20) -band 0x8) -ne 0) {
        throw "FAIL: Could not temporarily clear WS_EX_TOPMOST for Step 14 test!"
    }
    # 14a. 移至螢幕外並送出 WM_DISPLAYCHANGE -> 驗證拉回可視區
    [void][E2EFull.U32]::MoveWindow($main5, 9999, 200, $w14, $h14, $true)
    Start-Sleep -Milliseconds 150
    [void][E2EFull.U32]::SendMessageW($main5, 0x007E, [IntPtr]32, [IntPtr]::Zero) # WM_DISPLAYCHANGE
    Start-Sleep -Milliseconds 200
    $rAfterDisp = New-Object E2EFull.U32+RECT
    [void][E2EFull.U32]::GetWindowRect($main5, [ref]$rAfterDisp)
    if ($rAfterDisp.Left -ge 4000 -or $rAfterDisp.Left -lt -60) {
        throw "FAIL: WM_DISPLAYCHANGE did not pull off-screen main window back! got Left=$($rAfterDisp.Left)"
    }
    # 14b. 再次移至螢幕外並連續送出 PBT_APMRESUMEAUTOMATIC + PBT_APMRESUMESUSPEND -> 等待 2.5s 防抖計時器觸發
    [void][E2EFull.U32]::MoveWindow($main5, 9999, 200, $w14, $h14, $true)
    Start-Sleep -Milliseconds 150
    $retAuto = [E2EFull.U32]::SendMessageW($main5, 0x0218, [IntPtr]0x0012, [IntPtr]::Zero) # PBT_APMRESUMEAUTOMATIC
    $retSusp = [E2EFull.U32]::SendMessageW($main5, 0x0218, [IntPtr]0x0007, [IntPtr]::Zero) # PBT_APMRESUMESUSPEND
    if ($retAuto -ne [IntPtr]1 -or $retSusp -ne [IntPtr]1) {
        throw "FAIL: WM_POWERBROADCAST should return TRUE(1), got auto=$retAuto susp=$retSusp"
    }
    Start-Sleep -Milliseconds 3000
    $rAfterResume = New-Object E2EFull.U32+RECT
    [void][E2EFull.U32]::GetWindowRect($main5, [ref]$rAfterResume)
    if ($rAfterResume.Left -ge 4000 -or $rAfterResume.Left -lt -60) {
        throw "FAIL: Power resume timer did not pull off-screen main window back! got Left=$($rAfterResume.Left)"
    }
    if (([E2EFull.U32]::GetWindowLongW($main5, -20) -band 0x8) -eq 0) {
        throw "FAIL: Power resume timer did not restore WS_EX_TOPMOST!"
    }
    # 14c. 開啟設定模態對話框並移至螢幕外 -> 啟動第二實例驗證自動拉回對話框並喚醒
    $c14 = GetTopBarCoords $main5
    ClickAt $main5 $c14.SetX $c14.TopY
    $set14 = Wait-Window "StockTW_SettingsDlg_v2" 3000 -ProcessId $proc.Id
    if ($set14 -eq [IntPtr]::Zero) { throw "FAIL: Settings dialog did not open for Step 14c!" }
    $rDlg = New-Object E2EFull.U32+RECT
    [void][E2EFull.U32]::GetWindowRect($set14, [ref]$rDlg)
    [void][E2EFull.U32]::MoveWindow($set14, 9999, 200, ($rDlg.Right - $rDlg.Left), ($rDlg.Bottom - $rDlg.Top), $true)
    Start-Sleep -Milliseconds 150
    $dup14 = Start-Process $exe -PassThru
    if (-not $dup14.WaitForExit(4000)) {
        Stop-Process -Id $dup14.Id -Force -ErrorAction SilentlyContinue
        throw "FAIL: Second instance did not exit cleanly during modal dialog wake test!"
    }
    Start-Sleep -Milliseconds 250
    $rDlgAfter = New-Object E2EFull.U32+RECT
    [void][E2EFull.U32]::GetWindowRect($set14, [ref]$rDlgAfter)
    if ($rDlgAfter.Left -ge 4000 -or $rDlgAfter.Left -lt -60) {
        throw "FAIL: Single-instance wake did not pull off-screen modal dialog back! got Left=$($rDlgAfter.Left)"
    }
    [void][E2EFull.U32]::PostMessageW($set14, 0x0111, [IntPtr]2, [IntPtr]::Zero) # IDCANCEL
    [void](Wait-WindowClosed "StockTW_SettingsDlg_v2" 3000 -ProcessId $proc.Id)
    [void][E2EFull.U32]::PostMessageW($main5, 0x0010, [IntPtr]::Zero, [IntPtr]::Zero)
    if (-not $proc.WaitForExit(4000)) { throw "FAIL: Final exit failed!" }
    Write-Host "[PASS] 14. Power resume (WM_POWERBROADCAST), display change (WM_DISPLAYCHANGE) off-screen recovery, topmost restore, & modal wake verified (MainLeft=$($rAfterResume.Left), DlgLeft=$($rDlgAfter.Left))"

    Write-Host "`n=== ALL 20 FULL-FEATURE E2E TESTS PASSED! ==="
}
finally {
    if ($proc -and -not $proc.HasExited) {
        Stop-Process -Id $proc.Id -Force -ErrorAction SilentlyContinue
    }
    Get-Process -Name simple_stock -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
    if ($hadBackup -and (Test-Path $backupPath)) {
        if (Test-Path $cfgPath) {
            try { (Get-Item $cfgPath).IsReadOnly = $false } catch {}
        }
        Copy-Item $backupPath $cfgPath -Force
        Remove-Item $backupPath -Force -ErrorAction SilentlyContinue
    } elseif ($cfgPrepared -and -not $hadBackup -and (Test-Path $cfgPath)) {
        try { (Get-Item $cfgPath).IsReadOnly = $false } catch {}
        Remove-Item $cfgPath -Force -ErrorAction SilentlyContinue
    }
    if ($cfgPrepared) {
        Get-ChildItem "$cfgDir\config.dat*.bak" -ErrorAction SilentlyContinue | Where-Object {
            $preExistingBaks -notcontains $_.FullName
        } | Remove-Item -Force -ErrorAction SilentlyContinue
    }
    if ($regBackedUp) {
        try {
            if ($hadOrigAutoStart) {
                Set-ItemProperty -Path $runRegPath -Name $runRegName -Value $origAutoStart -ErrorAction SilentlyContinue
            } else {
                Remove-ItemProperty -Path $runRegPath -Name $runRegName -ErrorAction SilentlyContinue
            }
        } catch {}
    }
}
