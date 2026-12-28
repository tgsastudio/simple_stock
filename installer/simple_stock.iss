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
  SyncingTaskChecks: Boolean;
  DesktopIconCheck: TNewCheckBox;
  StartupCheck: TNewCheckBox;
  RunCheck: TNewCheckBox;

procedure OnTaskCheckClick(Sender: TObject);
begin
  if SyncingTaskChecks then
    Exit;
  if DesktopIconCheck.Checked then
    WizardSelectTasks('desktopicon')
  else
    WizardSelectTasks('!desktopicon');
  if StartupCheck.Checked then
    WizardSelectTasks('startup')
  else
    WizardSelectTasks('!startup');
end;

procedure OnRunCheckClick(Sender: TObject);
begin
  if SyncingTaskChecks then
    Exit;
  if WizardForm.RunList.Items.Count > 0 then
    WizardForm.RunList.Checked[0] := RunCheck.Checked;
end;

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
  Group1Label: TNewStaticText;
  Group2Label: TNewStaticText;
begin
  PrevVer := GetInstalledVersion();
  IsUpgradeInstall := (PrevVer <> '');
  InitialHasStartupReg := RegValueExists(HKCU, 'Software\Microsoft\Windows\CurrentVersion\Run', 'Stock TW');
  StartupTaskInitialized := False;
  StartupTaskTouchedByPage := False;
  SyncingTaskChecks := False;

  if PrevVer <> '' then
  begin
    WizardForm.WelcomeLabel2.Caption :=
      FmtMessage(CustomMessage('UpgradeNote'), [PrevVer]) + #13#10#13#10 +
      WizardForm.WelcomeLabel2.Caption;
  end;

  { Use native Win32 TNewCheckBox on SelectTasks and Finished pages to avoid
    TNewCheckListBox left-edge checkbox clipping under high DPI (e.g. 200%). }
  WizardForm.TasksList.Visible := False;
  WizardForm.TasksList.TabStop := False;

  Group1Label := TNewStaticText.Create(WizardForm);
  Group1Label.Parent := WizardForm.SelectTasksPage;
  Group1Label.ParentColor := True;
  Group1Label.Left := WizardForm.TasksList.Left;
  Group1Label.Top := WizardForm.TasksList.Top;
  Group1Label.Width := WizardForm.TasksList.Width;
  Group1Label.AutoSize := True;
  Group1Label.Caption := CustomMessage('AdditionalIcons');

  DesktopIconCheck := TNewCheckBox.Create(WizardForm);
  DesktopIconCheck.Parent := WizardForm.SelectTasksPage;
  DesktopIconCheck.ParentColor := True;
  DesktopIconCheck.Left := WizardForm.TasksList.Left + ScaleX(4);
  DesktopIconCheck.Top := Group1Label.Top + Group1Label.Height + ScaleY(6);
  DesktopIconCheck.Width := WizardForm.TasksList.Width - ScaleX(4);
  DesktopIconCheck.Height := ScaleY(24);
  DesktopIconCheck.Anchors := [akLeft, akTop, akRight];
  DesktopIconCheck.Caption := CustomMessage('CreateDesktopIcon');
  DesktopIconCheck.OnClick := @OnTaskCheckClick;

  Group2Label := TNewStaticText.Create(WizardForm);
  Group2Label.Parent := WizardForm.SelectTasksPage;
  Group2Label.ParentColor := True;
  Group2Label.Left := WizardForm.TasksList.Left;
  Group2Label.Top := DesktopIconCheck.Top + DesktopIconCheck.Height + ScaleY(14);
  Group2Label.Width := WizardForm.TasksList.Width;
  Group2Label.AutoSize := True;
  Group2Label.Caption := CustomMessage('StartupGroup');

  StartupCheck := TNewCheckBox.Create(WizardForm);
  StartupCheck.Parent := WizardForm.SelectTasksPage;
  StartupCheck.ParentColor := True;
  StartupCheck.Left := WizardForm.TasksList.Left + ScaleX(4);
  StartupCheck.Top := Group2Label.Top + Group2Label.Height + ScaleY(6);
  StartupCheck.Width := WizardForm.TasksList.Width - ScaleX(4);
  StartupCheck.Height := ScaleY(24);
  StartupCheck.Anchors := [akLeft, akTop, akRight];
  StartupCheck.Caption := CustomMessage('StartupTask');
  StartupCheck.OnClick := @OnTaskCheckClick;

  RunCheck := TNewCheckBox.Create(WizardForm);
  RunCheck.Parent := WizardForm.FinishedPage;
  RunCheck.ParentColor := True;
  RunCheck.Left := WizardForm.RunList.Left + ScaleX(4);
  RunCheck.Top := WizardForm.RunList.Top;
  RunCheck.Width := WizardForm.RunList.Width - ScaleX(4);
  RunCheck.Height := ScaleY(24);
  RunCheck.Anchors := [akLeft, akTop, akRight];
  RunCheck.Visible := False;
  RunCheck.OnClick := @OnRunCheckClick;
end;

procedure CurPageChanged(CurPageID: Integer);
begin
  if CurPageID = wpSelectTasks then
  begin
    if IsUpgradeInstall and (not StartupTaskInitialized) then
    begin
      StartupTaskInitialized := True;
      if InitialHasStartupReg then
        WizardSelectTasks('startup')
      else
        WizardSelectTasks('!startup');
    end;
    SyncingTaskChecks := True;
    try
      DesktopIconCheck.Checked := WizardIsTaskSelected('desktopicon');
      StartupCheck.Checked := WizardIsTaskSelected('startup');
    finally
      SyncingTaskChecks := False;
    end;
  end
  else if CurPageID = wpFinished then
  begin
    if WizardForm.RunList.Visible and (WizardForm.RunList.Items.Count > 0) then
    begin
      WizardForm.RunList.Visible := False;
      WizardForm.RunList.TabStop := False;
      RunCheck.SetBounds(
        WizardForm.RunList.Left + ScaleX(4),
        WizardForm.RunList.Top,
        WizardForm.RunList.Width - ScaleX(4),
        ScaleY(24)
      );
      RunCheck.Caption := WizardForm.RunList.ItemCaption[0];
      SyncingTaskChecks := True;
      try
        RunCheck.Checked := WizardForm.RunList.Checked[0];
      finally
        SyncingTaskChecks := False;
      end;
      RunCheck.Visible := True;
    end
    else
      RunCheck.Visible := False;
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
  Form := CreateCustomForm(400, 140, True, True);
  try
    Form.Caption := CustomMessage('DeleteDataTitle');
    Form.BorderStyle := bsDialog;
    Form.Position := poScreenCenter;
    Form.Color := clWindow;

    BottomPanel := TPanel.Create(Form);
    BottomPanel.Parent := Form;
    BottomPanel.Align := alBottom;
    BottomPanel.Height := ScaleY(44);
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
    IconImg.SetBounds(ScaleX(20), ScaleY(22), IconSize, IconSize);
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
    IconImg.Bitmap.Canvas.Font.Height := -((IconSize * 62) div 100);
    IconImg.Bitmap.Canvas.Font.Style := [fsBold];
    IconImg.Bitmap.Canvas.Font.Color := clWhite;
    IconImg.Bitmap.Canvas.Brush.Style := bsClear;
    TextW := IconImg.Bitmap.Canvas.TextWidth('?');
    TextH := IconImg.Bitmap.Canvas.TextHeight('?');
    IconImg.Bitmap.Canvas.TextOut((IconSize - TextW) div 2, (IconSize - TextH) div 2, '?');

    PromptLabel := TNewStaticText.Create(Form);
    PromptLabel.Parent := TopPanel;
    PromptLabel.Left := ScaleX(64);
    PromptLabel.Top := ScaleY(22);
    PromptLabel.Width := Form.ClientWidth - ScaleX(84);
    PromptLabel.WordWrap := True;
    PromptLabel.AutoSize := True;
    PromptLabel.Caption := CustomMessage('DeleteDataPrompt');

    ContentHeight := PromptLabel.Top + PromptLabel.Height + ScaleY(22);
    if ContentHeight < ScaleY(88) then
      ContentHeight := ScaleY(88);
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
      BtnW := MeasureLbl.Width + ScaleX(26);
      MeasureLbl.Caption := DeleteBtn.Caption;
      if MeasureLbl.Width + ScaleX(26) > BtnW then
        BtnW := MeasureLbl.Width + ScaleX(26);
    finally
      MeasureLbl.Free;
    end;
    if BtnW < ScaleX(96) then
      BtnW := ScaleX(96);
    MaxBtnW := (Form.ClientWidth - ScaleX(36)) div 2;
    if BtnW > MaxBtnW then
      BtnW := MaxBtnW;

    KeepBtn.Width := BtnW;
    KeepBtn.Height := ScaleY(26);
    KeepBtn.Left := Form.ClientWidth - KeepBtn.Width - ScaleX(14);
    KeepBtn.Top := ScaleY(9);
    KeepBtn.Anchors := [akRight, akBottom];
    KeepBtn.ModalResult := mrNo;
    KeepBtn.Cancel := True;
    KeepBtn.Default := True;

    DeleteBtn.Width := BtnW;
    DeleteBtn.Height := ScaleY(26);
    DeleteBtn.Left := KeepBtn.Left - DeleteBtn.Width - ScaleX(8);
    DeleteBtn.Top := ScaleY(9);
    DeleteBtn.Anchors := [akRight, akBottom];
    DeleteBtn.ModalResult := mrYes;

    Form.ActiveControl := KeepBtn;
    Form.FlipAndCenterIfNeeded(True, nil, False);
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
