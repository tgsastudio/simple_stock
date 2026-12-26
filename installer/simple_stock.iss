[Setup]
AppId={{8E9B7D4C-4B6E-4A2D-9C1F-51A2B3C4D5E6}
AppName=Stock TW
AppVersion=1.6.2
VersionInfoVersion=1.6.2.0
AppPublisher=tgsastudio
AppPublisherURL=https://github.com/tgsastudio/simple_stock
DefaultDirName={autopf}\Stock TW
DefaultGroupName=Stock TW
AllowNoIcons=yes
OutputDir=..\dist
OutputBaseFilename=StockTW-Setup-x64-v1.6.2
SetupIconFile=..\assets\icon.ico
UninstallDisplayIcon={app}\simple_stock.exe
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
PrivilegesRequired=lowest
ArchitecturesInstallIn64BitMode=x64compatible
ShowLanguageDialog=no
; Seamless in-place upgrade via Windows Restart Manager (no taskkill heuristics)
AppMutex=Local\simple_stock_app_mutex
UsePreviousAppDir=yes
UsePreviousGroup=yes
UsePreviousTasks=yes
UsePreviousLanguage=no
CloseApplications=yes
CloseApplicationsFilter=*.exe
RestartApplications=no

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"
Name: "chinesetraditional"; MessagesFile: "ChineseTraditional.isl"
Name: "chinesesimplified"; MessagesFile: "ChineseSimplified.isl"
Name: "japanese"; MessagesFile: "compiler:Languages\Japanese.isl"

[CustomMessages]
english.StartupTask=Start Stock TW automatically when Windows starts
english.StartupGroup=Startup Options:
english.UpgradeNote=An existing version of Stock TW was detected (%1). Continuing will upgrade in-place while keeping your watchlist and settings.
english.DeleteDataTitle=Uninstall
english.DeleteDataPrompt=Do you also want to delete your saved watchlist, holdings, and settings?%n%nChoose "Keep Data" to keep your encrypted data so it will be automatically loaded if you reinstall Stock TW later.
english.DeleteDataBtn=Delete Data
english.KeepDataBtn=Keep Data

chinesetraditional.StartupTask=開機時自動啟動 Stock TW
chinesetraditional.StartupGroup=啟動選項:
chinesetraditional.UpgradeNote=偵測到已安裝舊版 Stock TW (%1)。繼續安裝將會直接覆蓋升級，並完整保留您的自選股與持股設定。
chinesetraditional.DeleteDataTitle=解除安裝
chinesetraditional.DeleteDataPrompt=是否要一併刪除已儲存的自選股、持股成本與個人化設定？%n%n選擇「保留資料」將會保留您的加密資料，未來重新安裝 Stock TW 時會自動載入。
chinesetraditional.DeleteDataBtn=刪除資料
chinesetraditional.KeepDataBtn=保留資料

chinesesimplified.StartupTask=开机时自动启动 Stock TW
chinesesimplified.StartupGroup=启动选项:
chinesesimplified.UpgradeNote=检测到已安装旧版 Stock TW (%1)。继续安装将会直接覆盖升级，并完整保留您的自选股与持股设置。
chinesesimplified.DeleteDataTitle=卸载
chinesesimplified.DeleteDataPrompt=是否要一并删除已保存的自选股、持股成本与个性化设置？%n%n选择“保留数据”将会保留您的加密数据，未来重新安装 Stock TW 时会自动加载。
chinesesimplified.DeleteDataBtn=删除数据
chinesesimplified.KeepDataBtn=保留数据

japanese.StartupTask=Windows 起動時に Stock TW を自動起動する
japanese.StartupGroup=スタートアップオプション:
japanese.UpgradeNote=旧バージョンの Stock TW (%1) が検出されました。続行すると上書きアップグレードされ、ウォッチリストと保有設定はそのまま保持されます。
japanese.DeleteDataTitle=アンインストール
japanese.DeleteDataPrompt=保存されているウォッチリスト、保有コスト、および個人設定も削除しますか？%n%n「データを保持」を選択すると暗号化データが保持され、次回 Stock TW を再インストールした際に自動的に読み込まれます。
japanese.DeleteDataBtn=データを削除
japanese.KeepDataBtn=データを保持

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"
Name: "startup"; Description: "{cm:StartupTask}"; GroupDescription: "{cm:StartupGroup}"

[Files]
Source: "..\target\release\simple_stock.exe"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{group}\Stock TW"; Filename: "{app}\simple_stock.exe"
Name: "{group}\{cm:UninstallProgram,Stock TW}"; Filename: "{uninstallexe}"
Name: "{autodesktop}\Stock TW"; Filename: "{app}\simple_stock.exe"; Tasks: desktopicon

[Registry]
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "Stock TW"; ValueData: """{app}\simple_stock.exe"""; Flags: uninsdeletevalue; Check: ShouldWriteStartupEntry

[Run]
Filename: "{app}\simple_stock.exe"; Description: "{cm:LaunchProgram,Stock TW}"; Flags: nowait postinstall skipifsilent

[Code]
var
  IsUpgradeInstall: Boolean;
  InitialHasStartupReg: Boolean;
  StartupTaskInitialized: Boolean;
  StartupTaskTouchedByPage: Boolean;

function GetInstalledVersion(): String;
var
  UninstallKey: String;
  Ver: String;
begin
  Result := '';
  UninstallKey := 'Software\Microsoft\Windows\CurrentVersion\Uninstall\{8E9B7D4C-4B6E-4A2D-9C1F-51A2B3C4D5E6}_is1';
  if RegQueryStringValue(HKCU, UninstallKey, 'DisplayVersion', Ver) then
    Result := Ver
  else if RegQueryStringValue(HKLM, UninstallKey, 'DisplayVersion', Ver) then
    Result := Ver;
end;

procedure InitializeWizard();
var
  PrevVer: String;
begin
  PrevVer := GetInstalledVersion();
  IsUpgradeInstall := (PrevVer <> '');
  InitialHasStartupReg := RegValueExists(HKCU, 'Software\Microsoft\Windows\CurrentVersion\Run', 'Stock TW');
  StartupTaskInitialized := False;
  StartupTaskTouchedByPage := False;

  if PrevVer <> '' then
  begin
    WizardForm.WelcomeLabel2.Caption :=
      FmtMessage(CustomMessage('UpgradeNote'), [PrevVer]) + #13#10#13#10 +
      WizardForm.WelcomeLabel2.Caption;
  end;
end;

procedure CurPageChanged(CurPageID: Integer);
begin
  if (CurPageID = wpSelectTasks) and IsUpgradeInstall and (not StartupTaskInitialized) then
  begin
    StartupTaskInitialized := True;
    if InitialHasStartupReg then
      WizardSelectTasks('startup')
    else
      WizardSelectTasks('!startup');
  end;
end;

function NextButtonClick(CurPageID: Integer): Boolean;
begin
  Result := True;
  if CurPageID = wpSelectTasks then
    StartupTaskTouchedByPage := True;
end;

function ShouldWriteStartupEntry(): Boolean;
begin
  if IsUpgradeInstall and (not StartupTaskTouchedByPage) then
    Result := InitialHasStartupReg
  else
    Result := WizardIsTaskSelected('startup');
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  if (CurStep = ssPostInstall) and IsUpgradeInstall and StartupTaskTouchedByPage and InitialHasStartupReg and (not WizardIsTaskSelected('startup')) then
    RegDeleteValue(HKCU, 'Software\Microsoft\Windows\CurrentVersion\Run', 'Stock TW');
end;

function ConfirmDeleteUserData(): Boolean;
var
  Form: TSetupForm;
  TopPanel: TPanel;
  BottomPanel: TPanel;
  SepLine: TBevel;
  IconImg: TBitmapImage;
  PromptLabel: TNewStaticText;
  MeasureLbl: TNewStaticText;
  DeleteBtn: TNewButton;
  KeepBtn: TNewButton;
  IconSize: Integer;
  ContentHeight: Integer;
  TextW: Integer;
  TextH: Integer;
  BtnW: Integer;
  MaxBtnW: Integer;
  R: TRect;
begin
  Result := False;
  Form := CreateCustomForm(ScaleX(420), ScaleY(145), False, True);
  try
    Form.Caption := CustomMessage('DeleteDataTitle');
    Form.BorderStyle := bsDialog;
    Form.Position := poScreenCenter;
    Form.Color := clWindow;

    BottomPanel := TPanel.Create(Form);
    BottomPanel.Parent := Form;
    BottomPanel.Align := alBottom;
    BottomPanel.Height := ScaleY(46);
    BottomPanel.Color := clBtnFace;
    BottomPanel.BevelOuter := bvNone;

    SepLine := TBevel.Create(Form);
    SepLine.Parent := BottomPanel;
    SepLine.Align := alTop;
    SepLine.Height := ScaleY(1);
    SepLine.Shape := bsTopLine;

    TopPanel := TPanel.Create(Form);
    TopPanel.Parent := Form;
    TopPanel.Align := alClient;
    TopPanel.Color := clWindow;
    TopPanel.BevelOuter := bvNone;

    IconSize := ScaleY(32);
    IconImg := TBitmapImage.Create(Form);
    IconImg.Parent := TopPanel;
    IconImg.SetBounds(ScaleX(22), ScaleY(24), IconSize, IconSize);
    IconImg.Bitmap.Width := IconSize;
    IconImg.Bitmap.Height := IconSize;
    R.Left := 0;
    R.Top := 0;
    R.Right := IconSize;
    R.Bottom := IconSize;
    IconImg.Bitmap.Canvas.Brush.Color := clWindow;
    IconImg.Bitmap.Canvas.FillRect(R);
    IconImg.Bitmap.Canvas.Brush.Color := $00D77800;
    IconImg.Bitmap.Canvas.Pen.Color := $00D77800;
    IconImg.Bitmap.Canvas.Ellipse(0, 0, IconSize, IconSize);
    IconImg.Bitmap.Canvas.Font.Name := 'Segoe UI';
    IconImg.Bitmap.Canvas.Font.Size := 16;
    IconImg.Bitmap.Canvas.Font.Style := [fsBold];
    IconImg.Bitmap.Canvas.Font.Color := clWhite;
    IconImg.Bitmap.Canvas.Brush.Style := bsClear;
    TextW := IconImg.Bitmap.Canvas.TextWidth('?');
    TextH := IconImg.Bitmap.Canvas.TextHeight('?');
    IconImg.Bitmap.Canvas.TextOut((IconSize - TextW) div 2, (IconSize - TextH) div 2 - ScaleY(1), '?');

    PromptLabel := TNewStaticText.Create(Form);
    PromptLabel.Parent := TopPanel;
    PromptLabel.Left := ScaleX(68);
    PromptLabel.Top := ScaleY(24);
    PromptLabel.Width := Form.ClientWidth - ScaleX(88);
    PromptLabel.WordWrap := True;
    PromptLabel.AutoSize := True;
    PromptLabel.Caption := CustomMessage('DeleteDataPrompt');

    ContentHeight := PromptLabel.Top + PromptLabel.Height + ScaleY(24);
    if ContentHeight < ScaleY(96) then
      ContentHeight := ScaleY(96);
    Form.ClientHeight := ContentHeight + BottomPanel.Height;

    KeepBtn := TNewButton.Create(Form);
    KeepBtn.Parent := BottomPanel;
    KeepBtn.Caption := CustomMessage('KeepDataBtn');

    DeleteBtn := TNewButton.Create(Form);
    DeleteBtn.Parent := BottomPanel;
    DeleteBtn.Caption := CustomMessage('DeleteDataBtn');

    MeasureLbl := TNewStaticText.Create(Form);
    try
      MeasureLbl.Parent := BottomPanel;
      MeasureLbl.WordWrap := False;
      MeasureLbl.AutoSize := True;
      MeasureLbl.Caption := KeepBtn.Caption;
      BtnW := MeasureLbl.Width + ScaleX(28);
      MeasureLbl.Caption := DeleteBtn.Caption;
      if MeasureLbl.Width + ScaleX(28) > BtnW then
        BtnW := MeasureLbl.Width + ScaleX(28);
    finally
      MeasureLbl.Free;
    end;
    if BtnW < ScaleX(104) then
      BtnW := ScaleX(104);
    MaxBtnW := (Form.ClientWidth - ScaleX(38)) div 2;
    if BtnW > MaxBtnW then
      BtnW := MaxBtnW;

    KeepBtn.Width := BtnW;
    KeepBtn.Height := ScaleY(26);
    KeepBtn.Left := Form.ClientWidth - KeepBtn.Width - ScaleX(14);
    KeepBtn.Top := ScaleY(10);
    KeepBtn.ModalResult := mrNo;
    KeepBtn.Cancel := True;
    KeepBtn.Default := True;

    DeleteBtn.Width := BtnW;
    DeleteBtn.Height := ScaleY(26);
    DeleteBtn.Left := KeepBtn.Left - DeleteBtn.Width - ScaleX(10);
    DeleteBtn.Top := ScaleY(10);
    DeleteBtn.ModalResult := mrYes;

    Form.ActiveControl := KeepBtn;
    Result := (Form.ShowModal = mrYes);
  finally
    Form.Free;
  end;
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  AppDataDir: String;
  VendorDir: String;
  PortableDat: String;
  PortableJson: String;
begin
  if CurUninstallStep = usPostUninstall then
  begin
    RegDeleteValue(HKCU, 'Software\Microsoft\Windows\CurrentVersion\Run', 'Stock TW');
    if not UninstallSilent then
    begin
      AppDataDir := ExpandConstant('{userappdata}\tgsastudio\simple_stock');
      VendorDir := ExpandConstant('{userappdata}\tgsastudio');
      PortableDat := ExpandConstant('{app}\config.dat');
      PortableJson := ExpandConstant('{app}\config.json');

      if DirExists(AppDataDir) or FileExists(PortableDat) or FileExists(PortableJson) then
      begin
        if ConfirmDeleteUserData() then
        begin
          if DirExists(AppDataDir) then
            DelTree(AppDataDir, True, True, True);
          if DirExists(VendorDir) then
            RemoveDir(VendorDir);
          if FileExists(PortableDat) then
            DeleteFile(PortableDat);
          if FileExists(PortableJson) then
            DeleteFile(PortableJson);
        end;
      end;
    end;
  end;
end;
