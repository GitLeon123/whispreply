; Per-user installer, needs no administrator rights.
; makensis -DVERSION=1.0.0 -DSTAGE=<folder> -DOUT=<file> setup.nsi
Unicode true
!include MUI2.nsh
!define KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\Whisprfy"

Name "Whisprfy"
OutFile "${OUT}"
RequestExecutionLevel user
InstallDir "$LOCALAPPDATA\Programs\Whisprfy"
InstallDirRegKey HKCU "${KEY}" "InstallLocation"
SetCompressor /SOLID lzma
ManifestDPIAware true
VIProductVersion "${VERSION}.0"
VIAddVersionKey /LANG=0 "ProductName" "Whisprfy"
VIAddVersionKey /LANG=0 "FileDescription" "Whisprfy Setup"
VIAddVersionKey /LANG=0 "FileVersion" "${VERSION}"
VIAddVersionKey /LANG=0 "ProductVersion" "${VERSION}"
VIAddVersionKey /LANG=0 "LegalCopyright" ""

!define MUI_ICON "..\assets\whisprfy.ico"
!define MUI_UNICON "..\assets\whisprfy.ico"
!define MUI_FINISHPAGE_RUN "$INSTDIR\Whisprfy.exe"
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "German"
!insertmacro MUI_LANGUAGE "English"

; A running copy locks its exe. Settings are saved on every change, so ending it loses nothing.
!macro CloseApp
  ${If} ${FileExists} "$INSTDIR\Whisprfy.exe"
    ClearErrors
    Delete "$INSTDIR\Whisprfy.exe"
    ${If} ${Errors}
      nsExec::Exec 'taskkill /F /IM Whisprfy.exe'
      Pop $0
      Sleep 800
    ${EndIf}
  ${EndIf}
!macroend

Section
  !insertmacro CloseApp
  SetOutPath "$INSTDIR"
  File "${STAGE}\Whisprfy.exe"
  File "${STAGE}\Lizenzen.txt"
  WriteUninstaller "$INSTDIR\Uninstall.exe"
  CreateShortcut "$SMPROGRAMS\Whisprfy.lnk" "$INSTDIR\Whisprfy.exe"
  WriteRegStr HKCU "${KEY}" "DisplayName" "Whisprfy"
  WriteRegStr HKCU "${KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${KEY}" "DisplayIcon" "$INSTDIR\Whisprfy.exe"
  WriteRegStr HKCU "${KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${KEY}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegStr HKCU "${KEY}" "QuietUninstallString" '"$INSTDIR\Uninstall.exe" /S'
  WriteRegDWORD HKCU "${KEY}" "EstimatedSize" 66000
  WriteRegDWORD HKCU "${KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${KEY}" "NoRepair" 1
SectionEnd

Section "Uninstall"
  !insertmacro CloseApp
  Delete "$INSTDIR\Whisprfy.exe"
  Delete "$INSTDIR\Lizenzen.txt"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\Whisprfy.lnk"
  ; only our own autostart entry, a portable copy may have set another path
  ReadRegStr $0 HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "Whisprfy"
  ${If} $0 == '"$INSTDIR\Whisprfy.exe" --hidden'
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "Whisprfy"
  ${EndIf}
  DeleteRegKey HKCU "${KEY}"
  MessageBox MB_YESNO|MB_ICONQUESTION|MB_DEFBUTTON2 "Auch Einstellungen, Verlauf und geladene Modelle löschen?" /SD IDNO IDNO keep
    RMDir /r "$APPDATA\Whisprfy"
    RMDir /r "$LOCALAPPDATA\Whisprfy"
  keep:
SectionEnd
