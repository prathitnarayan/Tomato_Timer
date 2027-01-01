; Makes TomatoTimerSetup.exe. Installs for the current user only, so Windows asks for no admin password.
;   makensis /DVERSION=1.0.0 /DEXE=path\to\TomatoTimer.exe /DOUT=path\to\TomatoTimerSetup.exe installer.nsi
;   add /DLOADER=path\to\WebView2Loader.dll only for exes built with the GNU toolchain
Unicode true
!include MUI2.nsh
!define APP "Tomato Timer"
!define UNINST "Software\Microsoft\Windows\CurrentVersion\Uninstall\TomatoTimer"

Name "${APP}"
OutFile "${OUT}"
InstallDir "$LOCALAPPDATA\Programs\Tomato Timer"
InstallDirRegKey HKCU "${UNINST}" "InstallLocation"
RequestExecutionLevel user
SetCompressor /SOLID lzma
VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "${APP}"
VIAddVersionKey "FileDescription" "${APP} installer"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" "MIT License"

!define MUI_ICON "icon.ico"
!define MUI_UNICON "icon.ico"
!define MUI_FINISHPAGE_RUN "$INSTDIR\TomatoTimer.exe"
!define MUI_FINISHPAGE_RUN_TEXT "Open Tomato Timer"
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

; Asks a running copy to close, and waits until its file can be replaced.
!macro CLOSE_APP
  ${If} ${FileExists} "$INSTDIR\TomatoTimer.exe"
    ExecWait '"$INSTDIR\TomatoTimer.exe" --quit'
    Sleep 1500
  ${EndIf}
!macroend

Section
  !insertmacro CLOSE_APP
  SetOutPath "$INSTDIR"
  File "/oname=TomatoTimer.exe" "${EXE}"
!ifdef LOADER
  File "/oname=WebView2Loader.dll" "${LOADER}"
!endif
  File "/oname=LICENSE.txt" "..\LICENSE"
  WriteUninstaller "$INSTDIR\Uninstall.exe"
  CreateShortcut "$SMPROGRAMS\${APP}.lnk" "$INSTDIR\TomatoTimer.exe"
  WriteRegStr HKCU "${UNINST}" "DisplayName" "${APP}"
  WriteRegStr HKCU "${UNINST}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINST}" "DisplayIcon" "$INSTDIR\TomatoTimer.exe"
  WriteRegStr HKCU "${UNINST}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINST}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegDWORD HKCU "${UNINST}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINST}" "NoRepair" 1
SectionEnd

; Tasks and history in %APPDATA%\Tomato Timer stay, in case you install it again.
Section "Uninstall"
  !insertmacro CLOSE_APP
  Delete "$INSTDIR\TomatoTimer.exe"
  Delete "$INSTDIR\WebView2Loader.dll"
  Delete "$INSTDIR\LICENSE.txt"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\${APP}.lnk"
  RMDir /r "$LOCALAPPDATA\Tomato Timer\WebView2"
  RMDir "$LOCALAPPDATA\Tomato Timer"
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "${APP}"
  DeleteRegKey HKCU "Software\Classes\AppUserModelId\TomatoTimer.App"
  DeleteRegKey HKCU "${UNINST}"
SectionEnd
