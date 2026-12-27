; Per-user installer, needs no administrator rights.
; makensis -DVERSION=1.0.0 -DSTAGE=<folder> -DOUT=<file> setup.nsi
Unicode true
!include MUI2.nsh
!define KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\Whispreply"

Name "Whispreply"
OutFile "${OUT}"
RequestExecutionLevel user
InstallDir "$LOCALAPPDATA\Programs\Whispreply"
InstallDirRegKey HKCU "${KEY}" "InstallLocation"
SetCompressor /SOLID lzma
ManifestDPIAware true
VIProductVersion "${VERSION}.0"
VIAddVersionKey /LANG=0 "ProductName" "Whispreply"
VIAddVersionKey /LANG=0 "FileDescription" "Whispreply Setup"
VIAddVersionKey /LANG=0 "FileVersion" "${VERSION}"
VIAddVersionKey /LANG=0 "ProductVersion" "${VERSION}"
VIAddVersionKey /LANG=0 "LegalCopyright" ""

!define MUI_ICON "..\assets\whispreply.ico"
!define MUI_UNICON "..\assets\whispreply.ico"
!define MUI_FINISHPAGE_RUN "$INSTDIR\Whispreply.exe"
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "German"
!insertmacro MUI_LANGUAGE "English"

; A running copy locks its exe. Settings are saved on every change, so ending it loses nothing.
!macro CloseApp
  ${If} ${FileExists} "$INSTDIR\Whispreply.exe"
    ClearErrors
    Delete "$INSTDIR\Whispreply.exe"
    ${If} ${Errors}
      nsExec::Exec 'taskkill /F /IM Whispreply.exe'
      Pop $0
      Sleep 800
    ${EndIf}
  ${EndIf}
!macroend

Section
  !insertmacro CloseApp
  SetOutPath "$INSTDIR"
  File "${STAGE}\Whispreply.exe"
  File "${STAGE}\Licenses.txt"
  WriteUninstaller "$INSTDIR\Uninstall.exe"
  CreateShortcut "$SMPROGRAMS\Whispreply.lnk" "$INSTDIR\Whispreply.exe"
  WriteRegStr HKCU "${KEY}" "DisplayName" "Whispreply"
  WriteRegStr HKCU "${KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${KEY}" "DisplayIcon" "$INSTDIR\Whispreply.exe"
  WriteRegStr HKCU "${KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${KEY}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegStr HKCU "${KEY}" "QuietUninstallString" '"$INSTDIR\Uninstall.exe" /S'
  WriteRegDWORD HKCU "${KEY}" "EstimatedSize" 66000
  WriteRegDWORD HKCU "${KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${KEY}" "NoRepair" 1
SectionEnd

Section "Uninstall"
  !insertmacro CloseApp
  Delete "$INSTDIR\Whispreply.exe"
  Delete "$INSTDIR\Licenses.txt"
  Delete "$INSTDIR\Lizenzen.txt" ; left by versions up to 1.1.0
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\Whispreply.lnk"
  ; only our own autostart entry, a portable copy may have set another path
  ReadRegStr $0 HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "Whispreply"
  ${If} $0 == '"$INSTDIR\Whispreply.exe" --hidden'
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "Whispreply"
  ${EndIf}
  DeleteRegKey HKCU "${KEY}"
  MessageBox MB_YESNO|MB_ICONQUESTION|MB_DEFBUTTON2 "Auch Einstellungen, Statistiken, alten Verlauf und geladene Modelle löschen?" /SD IDNO IDNO keep
    RMDir /r "$APPDATA\Whispreply"
    RMDir /r "$LOCALAPPDATA\Whispreply"
  keep:
SectionEnd
