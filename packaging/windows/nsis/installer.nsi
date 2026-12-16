; Standalone Windows NSIS Installer for Orbit (Native GPUI)
; Required defines passed via makensis -D...:
;   -DVERSION=0.22.0
;   -DOUTFILE=dist/orbit-native-0.22.0-windows-x64-setup.exe
;   -DBINARY_PATH=target/release/orbit.exe
;   -DLICENSE_PATH=LICENSE
;   -DTHIRD_PARTY_LICENSES_PATH=THIRD_PARTY_LICENSES.txt
;   -DICON_PATH=assets/icons/icon.ico
;   -DHEADER_IMAGE=packaging/windows/nsis/header.bmp
;   -DSIDEBAR_IMAGE=packaging/windows/nsis/sidebar.bmp

Unicode true
ManifestDPIAware true
ManifestDPIAwareness PerMonitorV2
SetCompressor /SOLID lzma
RequestExecutionLevel user

!include "MUI2.nsh"
!include "nsDialogs.nsh"
!include "LogicLib.nsh"
!include "FileFunc.nsh"
!include "x64.nsh"

!ifndef PRODUCTNAME
  !define PRODUCTNAME "Orbit"
!endif
!ifndef MANUFACTURER
  !define MANUFACTURER "Orbit"
!endif
!ifndef COPYRIGHT
  !define COPYRIGHT "Copyright (c) Orbit Contributors"
!endif
!ifndef VERSION
  !define VERSION "0.0.0"
!endif
!ifndef VI_VERSION
  !define VI_VERSION "${VERSION}.0"
!endif
!ifndef MAINBINARYNAME
  !define MAINBINARYNAME "orbit.exe"
!endif
!ifndef OUTFILE
  !define OUTFILE "orbit-native-${VERSION}-windows-x64-setup.exe"
!endif
!ifndef BINARY_PATH
  !define BINARY_PATH "target\release\orbit.exe"
!endif
!ifndef LICENSE_PATH
  !define LICENSE_PATH "LICENSE"
!endif
!ifndef THIRD_PARTY_LICENSES_PATH
  !define THIRD_PARTY_LICENSES_PATH "THIRD_PARTY_LICENSES.txt"
!endif
!ifndef ICON_PATH
  !define ICON_PATH "assets\icons\icon.ico"
!endif
!ifndef HEADER_IMAGE
  !define HEADER_IMAGE "packaging\windows\nsis\header.bmp"
!endif
!ifndef SIDEBAR_IMAGE
  !define SIDEBAR_IMAGE "packaging\windows\nsis\sidebar.bmp"
!endif

!define UNINSTKEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\${PRODUCTNAME}"
!define MANUKEY "Software\${MANUFACTURER}"
!define MANUPRODUCTKEY "${MANUKEY}\${PRODUCTNAME}"
!define RUNKEY "Software\Microsoft\Windows\CurrentVersion\Run"

Name "${PRODUCTNAME}"
BrandingText "${COPYRIGHT}"
OutFile "${OUTFILE}"
InstallDir "$LOCALAPPDATA\${PRODUCTNAME}"
InstallDirRegKey HKCU "${UNINSTKEY}" "InstallLocation"

VIProductVersion "${VI_VERSION}"
VIAddVersionKey "ProductName" "${PRODUCTNAME}"
VIAddVersionKey "FileDescription" "${PRODUCTNAME} Setup"
VIAddVersionKey "LegalCopyright" "${COPYRIGHT}"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "ProductVersion" "${VERSION}"

Var PassiveMode
Var UpdateMode
Var OldMainBinaryName
Var TasksPage
Var TasksDesktopCheckbox
Var TasksStartMenuCheckbox
Var TasksStartupCheckbox
Var CreateDesktopShortcut
Var CreateStartMenuShortcut
Var LaunchOnStartup
Var PurgeOrbitConfigCheckbox
Var PurgeOrbitConfig

; MUI configuration
!define MUI_ABORTWARNING
!define MUI_ICON "${ICON_PATH}"
!define MUI_UNICON "${ICON_PATH}"
!define MUI_HEADERIMAGE
!define MUI_HEADERIMAGE_BITMAP "${HEADER_IMAGE}"
!define MUI_HEADERIMAGE_UNBITMAP "${HEADER_IMAGE}"
!define MUI_WELCOMEFINISHPAGE_BITMAP "${SIDEBAR_IMAGE}"
!define MUI_UNWELCOMEFINISHPAGE_BITMAP "${SIDEBAR_IMAGE}"

!define MUI_LANGDLL_REGISTRY_ROOT "HKCU"
!define MUI_LANGDLL_REGISTRY_KEY "${MANUPRODUCTKEY}"
!define MUI_LANGDLL_REGISTRY_VALUENAME "Installer Language"

; Installer pages
!define MUI_PAGE_CUSTOMFUNCTION_PRE SkipIfPassive
!insertmacro MUI_PAGE_WELCOME

!define MUI_PAGE_CUSTOMFUNCTION_PRE SkipIfPassive
!insertmacro MUI_PAGE_LICENSE "${LICENSE_PATH}"

!define MUI_PAGE_CUSTOMFUNCTION_PRE SkipIfPassive
!insertmacro MUI_PAGE_DIRECTORY

Page custom TasksPageCreate TasksPageLeave

!insertmacro MUI_PAGE_INSTFILES

!define MUI_FINISHPAGE_RUN "$INSTDIR\${MAINBINARYNAME}"
!define MUI_PAGE_CUSTOMFUNCTION_PRE SkipIfPassive
!insertmacro MUI_PAGE_FINISH

; Uninstaller pages
!insertmacro MUI_UNPAGE_WELCOME
UninstPage custom un.PurgePageCreate un.PurgePageLeave
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_UNPAGE_FINISH

; Languages
!insertmacro MUI_LANGUAGE "English"
!insertmacro MUI_LANGUAGE "Vietnamese"

!include "languages\English.custom.nsh"
!include "languages\Vietnamese.custom.nsh"

!macro RemoveLegacyTauriFiles
  ; Clean up legacy Tauri v0.20.x binaries and top-level Start Menu shortcut
  Delete /REBOOTOK "$INSTDIR\orbit-app.exe"
  Delete /REBOOTOK "$INSTDIR\orbit-gpui.exe"
  Delete "$SMPROGRAMS\${PRODUCTNAME}.lnk"
!macroend

Function .onInit
  SetShellVarContext current
  StrCpy $CreateDesktopShortcut 1
  StrCpy $CreateStartMenuShortcut 1
  ReadRegStr $R3 HKCU "${RUNKEY}" "${PRODUCTNAME}"
  ${If} $R3 != ""
    StrCpy $LaunchOnStartup 1
  ${Else}
    StrCpy $LaunchOnStartup 0
  ${EndIf}
  StrCpy $PassiveMode 0
  StrCpy $UpdateMode 0

  ${GetParameters} $R0
  ${GetOptions} $R0 "/P" $R1
  ${IfNot} ${Errors}
    StrCpy $PassiveMode 1
  ${EndIf}
  ${GetOptions} $R0 "/UPDATE" $R1
  ${IfNot} ${Errors}
    StrCpy $UpdateMode 1
    StrCpy $PassiveMode 1
  ${EndIf}

  ${If} $PassiveMode != 1
  ${AndIfNot} ${Silent}
    !insertmacro MUI_LANGDLL_DISPLAY
  ${EndIf}

  ; Detect legacy per-machine (HKLM) installation and inform user
  SetRegView 64
  ReadRegStr $R2 HKLM "${UNINSTKEY}" "UninstallString"
  ${If} $R2 != ""
  ${AndIf} $PassiveMode != 1
  ${AndIfNot} ${Silent}
    MessageBox MB_OK|MB_ICONINFORMATION "$(perMachineInstallDetected)"
  ${EndIf}
FunctionEnd

Function SkipIfPassive
  ${If} $PassiveMode == 1
    Abort
  ${EndIf}
FunctionEnd

Function TasksPageCreate
  ${If} $PassiveMode == 1
    Abort
  ${EndIf}

  !insertmacro MUI_HEADER_TEXT "$(tasksPageTitle)" "$(tasksPageSubtitle)"
  nsDialogs::Create 1018
  Pop $TasksPage
  ${If} $TasksPage == error
    Abort
  ${EndIf}

  ${NSD_CreateLabel} 0 0 100% 12u "$(tasksGroupShortcuts)"
  Pop $0

  ${NSD_CreateCheckbox} 12u 16u 100% 12u "$(taskDesktopShortcut)"
  Pop $TasksDesktopCheckbox
  ${If} $CreateDesktopShortcut == 1
    ${NSD_Check} $TasksDesktopCheckbox
  ${EndIf}

  ${NSD_CreateCheckbox} 12u 32u 100% 12u "$(taskStartMenuShortcut)"
  Pop $TasksStartMenuCheckbox
  ${If} $CreateStartMenuShortcut == 1
    ${NSD_Check} $TasksStartMenuCheckbox
  ${EndIf}

  ${NSD_CreateLabel} 0 54u 100% 12u "$(tasksGroupStartup)"
  Pop $0

  ${NSD_CreateCheckbox} 12u 70u 100% 12u "$(taskLaunchOnStartup)"
  Pop $TasksStartupCheckbox
  ${If} $LaunchOnStartup == 1
    ${NSD_Check} $TasksStartupCheckbox
  ${EndIf}

  nsDialogs::Show
FunctionEnd

Function TasksPageLeave
  ${NSD_GetState} $TasksDesktopCheckbox $CreateDesktopShortcut
  ${NSD_GetState} $TasksStartMenuCheckbox $CreateStartMenuShortcut
  ${NSD_GetState} $TasksStartupCheckbox $LaunchOnStartup
FunctionEnd

Section "Install"
  SetShellVarContext current
  SetOutPath "$INSTDIR"

  ; Remove previous binary if renamed and clean up legacy Tauri v0.20.x artifacts
  ReadRegStr $OldMainBinaryName HKCU "${UNINSTKEY}" "MainBinaryName"
  ${If} $OldMainBinaryName != ""
  ${AndIf} $OldMainBinaryName != "${MAINBINARYNAME}"
    Delete /REBOOTOK "$INSTDIR\$OldMainBinaryName"
  ${EndIf}
  !insertmacro RemoveLegacyTauriFiles

  File "/oname=${MAINBINARYNAME}" "${BINARY_PATH}"
  File "/oname=LICENSE" "${LICENSE_PATH}"
  File "/oname=THIRD_PARTY_LICENSES.txt" "${THIRD_PARTY_LICENSES_PATH}"

  WriteUninstaller "$INSTDIR\uninstall.exe"

  ; Write per-user uninstall metadata
  WriteRegStr HKCU "${UNINSTKEY}" "DisplayName" "${PRODUCTNAME}"
  WriteRegStr HKCU "${UNINSTKEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINSTKEY}" "Publisher" "${MANUFACTURER}"
  WriteRegStr HKCU "${UNINSTKEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTKEY}" "MainBinaryName" "${MAINBINARYNAME}"
  WriteRegStr HKCU "${UNINSTKEY}" "DisplayIcon" "$INSTDIR\${MAINBINARYNAME},0"
  WriteRegStr HKCU "${UNINSTKEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKCU "${UNINSTKEY}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegDWORD HKCU "${UNINSTKEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINSTKEY}" "NoRepair" 1

  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  IntFmt $0 "0x%08X" $0
  WriteRegDWORD HKCU "${UNINSTKEY}" "EstimatedSize" "$0"

  ; Shortcuts
  ${If} $CreateDesktopShortcut == 1
    CreateShortcut "$DESKTOP\${PRODUCTNAME}.lnk" "$INSTDIR\${MAINBINARYNAME}"
  ${EndIf}

  ${If} $CreateStartMenuShortcut == 1
    CreateDirectory "$SMPROGRAMS\${PRODUCTNAME}"
    CreateShortcut "$SMPROGRAMS\${PRODUCTNAME}\${PRODUCTNAME}.lnk" "$INSTDIR\${MAINBINARYNAME}"
    CreateShortcut "$SMPROGRAMS\${PRODUCTNAME}\Uninstall ${PRODUCTNAME}.lnk" "$INSTDIR\uninstall.exe"
  ${EndIf}

  ; Launch on startup
  ${If} $LaunchOnStartup == 1
    WriteRegStr HKCU "${RUNKEY}" "${PRODUCTNAME}" '"$INSTDIR\${MAINBINARYNAME}"'
  ${Else}
    DeleteRegValue HKCU "${RUNKEY}" "${PRODUCTNAME}"
  ${EndIf}
SectionEnd

Function un.onInit
  SetShellVarContext current
  StrCpy $PurgeOrbitConfig 0
  !insertmacro MUI_UNGETLANGUAGE
FunctionEnd

Function un.PurgePageCreate
  nsDialogs::Create 1018
  Pop $0
  ${If} $0 == error
    Abort
  ${EndIf}

  ${NSD_CreateCheckbox} 0 16u 100% 12u "$(purgeOrbitConfigData)"
  Pop $PurgeOrbitConfigCheckbox
  nsDialogs::Show
FunctionEnd

Function un.PurgePageLeave
  ${NSD_GetState} $PurgeOrbitConfigCheckbox $PurgeOrbitConfig
FunctionEnd

Section "Uninstall"
  SetShellVarContext current

  Delete "$INSTDIR\${MAINBINARYNAME}"
  Delete "$INSTDIR\LICENSE"
  Delete "$INSTDIR\THIRD_PARTY_LICENSES.txt"
  Delete "$INSTDIR\uninstall.exe"
  !insertmacro RemoveLegacyTauriFiles
  RMDir "$INSTDIR"

  Delete "$DESKTOP\${PRODUCTNAME}.lnk"
  Delete "$SMPROGRAMS\${PRODUCTNAME}\${PRODUCTNAME}.lnk"
  Delete "$SMPROGRAMS\${PRODUCTNAME}\Uninstall ${PRODUCTNAME}.lnk"
  RMDir "$SMPROGRAMS\${PRODUCTNAME}"

  DeleteRegValue HKCU "${RUNKEY}" "${PRODUCTNAME}"
  DeleteRegKey HKCU "${UNINSTKEY}"
  DeleteRegKey /ifempty HKCU "${MANUPRODUCTKEY}"
  DeleteRegKey /ifempty HKCU "${MANUKEY}"

  ${If} $PurgeOrbitConfig == 1
    RMDir /r "$PROFILE\.orbit"
  ${EndIf}
SectionEnd
