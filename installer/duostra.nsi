; Setup wizard, installed for the current user. Built by `cargo xtask dist`, which passes VERSION.
; Installed copies run it as `--updated /S --force-run`, the same way the 1.0.x (Electron) updater does.
Unicode true
!include MUI2.nsh
!include FileFunc.nsh
!include LogicLib.nsh

!define ID "7809f676-b3cf-5ab2-be46-6914a5b4e7a5" ; the 1.0.x installer's id, so this replaces its entry
!define UNINSTALL "Software\Microsoft\Windows\CurrentVersion\Uninstall\${ID}"

Name "Duostra"
OutFile "..\release\Duostra-Setup.exe"
InstallDir "$LOCALAPPDATA\Programs\Duostra"
InstallDirRegKey HKCU "Software\${ID}" "InstallLocation"
RequestExecutionLevel user
SetCompressor /SOLID lzma
ManifestDPIAware true
VIProductVersion "${VERSION}.0"
VIAddVersionKey ProductName "Duostra"
VIAddVersionKey FileDescription "Duostra Setup"
VIAddVersionKey FileVersion "${VERSION}"
VIAddVersionKey ProductVersion "${VERSION}"
VIAddVersionKey LegalCopyright "MIT License"

!define MUI_ICON "..\crates\desktop\icon.ico"
!define MUI_UNICON "..\crates\desktop\icon.ico"
!define MUI_FINISHPAGE_RUN "$INSTDIR\Duostra.exe"
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

Var Updated
Var Restart
Var DesktopIcon

; Waits up to 30 s for a running copy to end (it just started this setup), then offers to close it.
!macro WaitForExit un
Function ${un}WaitForExit
  StrCpy $1 0
  ${Do}
    ${IfNot} ${FileExists} "$INSTDIR\Duostra.exe"
      Return
    ${EndIf}
    ClearErrors
    FileOpen $0 "$INSTDIR\Duostra.exe" a ; fails while the program runs
    ${IfNot} ${Errors}
      FileClose $0
      Return
    ${EndIf}
    ${If} $1 >= 60
    ${OrIfNot} ${Silent}
      MessageBox MB_OKCANCEL|MB_ICONEXCLAMATION "Duostra is running.$\nClick OK to close it." /SD IDCANCEL IDOK close
      Abort
      close:
      nsExec::Exec 'taskkill /F /IM Duostra.exe /FI "USERNAME eq $%USERNAME%"'
      Pop $0
    ${EndIf}
    Sleep 500
    IntOp $1 $1 + 1
  ${Loop}
FunctionEnd
!macroend
!insertmacro WaitForExit ""
!insertmacro WaitForExit "un."

Function .onInit
  ${GetParameters} $R0
  ClearErrors
  ${GetOptions} $R0 "--updated" $R1
  ${IfNot} ${Errors}
    StrCpy $Updated 1
  ${EndIf}
  ClearErrors
  ${GetOptions} $R0 "--force-run" $R1
  ${IfNot} ${Errors}
    StrCpy $Restart 1
  ${EndIf}
FunctionEnd

Section
  Call WaitForExit
  ${If} $Updated != 1
  ${OrIf} ${FileExists} "$DESKTOP\Duostra.lnk"
    StrCpy $DesktopIcon 1
  ${EndIf}

  ; 1.0.x: remove the Electron files here, by name. Its own uninstaller can't run in place: it fails to move
  ; itself and puts everything back. The user's data is in %APPDATA%\Duostra and stays.
  ReadRegStr $R2 HKCU "Software\${ID}" "InstallLocation"
  ${If} $R2 != ""
  ${AndIf} ${FileExists} "$R2\resources\app.asar"
    DetailPrint "Removing the previous version"
    RMDir /r "$R2\locales"
    Delete "$R2\chrome_*_percent.pak"
    Delete "$R2\d3dcompiler_47.dll"
    Delete "$R2\dxcompiler.dll"
    Delete "$R2\dxil.dll"
    Delete "$R2\electron_wer.dll"
    Delete "$R2\ffmpeg.dll"
    Delete "$R2\icudtl.dat"
    Delete "$R2\libEGL.dll"
    Delete "$R2\libGLESv2.dll"
    Delete "$R2\LICENSE.electron.txt"
    Delete "$R2\LICENSES.chromium.html"
    Delete "$R2\resources.pak"
    Delete "$R2\snapshot_blob.bin"
    Delete "$R2\v8_context_snapshot.bin"
    Delete "$R2\vk_swiftshader.dll"
    Delete "$R2\vk_swiftshader_icd.json"
    Delete "$R2\vulkan-1.dll"
    Delete "$R2\Duostra.exe"
    Delete "$R2\Uninstall Duostra.exe"
    RMDir /r "$R2\resources" ; last: app.asar marks an unfinished removal
    RMDir "$R2"
  ${EndIf}
  SetOutPath $INSTDIR
  ClearErrors
  File "/oname=Duostra.exe" "..\target\release\Duostra.exe"
  ${If} ${Errors}
    SetErrorLevel 2
    Abort "Could not write Duostra.exe"
  ${EndIf}
  WriteUninstaller "$INSTDIR\Uninstall Duostra.exe"

  CreateShortcut "$SMPROGRAMS\Duostra.lnk" "$INSTDIR\Duostra.exe"
  ${If} $DesktopIcon == 1
    CreateShortcut "$DESKTOP\Duostra.lnk" "$INSTDIR\Duostra.exe"
  ${EndIf}

  WriteRegStr HKCU "Software\${ID}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTALL}" "DisplayName" "Duostra ${VERSION}"
  WriteRegStr HKCU "${UNINSTALL}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINSTALL}" "DisplayIcon" "$INSTDIR\Duostra.exe,0"
  WriteRegStr HKCU "${UNINSTALL}" "UninstallString" '"$INSTDIR\Uninstall Duostra.exe"'
  WriteRegStr HKCU "${UNINSTALL}" "QuietUninstallString" '"$INSTDIR\Uninstall Duostra.exe" /S'
  WriteRegDWORD HKCU "${UNINSTALL}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINSTALL}" "NoRepair" 1
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  WriteRegDWORD HKCU "${UNINSTALL}" "EstimatedSize" $0

  ${If} $Restart == 1
    Exec '"$INSTDIR\Duostra.exe"'
  ${EndIf}
SectionEnd

; Settings, sign-ins and history in %APPDATA%\Duostra stay, as with 1.0.x.
Section Uninstall
  Call un.WaitForExit
  Delete "$INSTDIR\Duostra.exe"
  Delete "$INSTDIR\Uninstall Duostra.exe"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\Duostra.lnk"
  Delete "$DESKTOP\Duostra.lnk"
  RMDir /r "$LOCALAPPDATA\Duostra\updates"
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "electron.app.Duostra"
  DeleteRegKey HKCU "${UNINSTALL}"
  DeleteRegKey HKCU "Software\${ID}"
SectionEnd
