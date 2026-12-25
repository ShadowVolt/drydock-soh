; SPDX-License-Identifier: MIT
; Drydock's Windows installer: this user only, no administrator. The first time it asks for the folder; after that it stays there.
;
; A script of our own in place of electron-builder's: that one calls the StdUtils plug-in (LGPL 2.1, as the head of
; app-builder-lib/templates/nsis/include/StdUtils.nsh says) for its command line and for starting the app, so NSIS packs
; StdUtils.dll into every installer and uninstaller made from it, whichever way the app itself is packed. This one uses
; only what comes with NSIS: the System and nsExec plug-ins and its own zlib compression. Keep it so: a macro of
; StdUtils, or of electron-builder's own templates, brings the plug-in back.
;
; electron-builder finds this file by its name (build/installer.nsi), puts its own header before it and gives the
; defines: PRODUCT_NAME, PRODUCT_FILENAME (Drydock), APP_FILENAME (drydock), APP_GUID, VERSION, COMPANY_NAME,
; SHORTCUT_NAME, PROJECT_DIR, MUI_ICON, UNINSTALL_APP_KEY. The app comes from release/win-unpacked.

!include "MUI2.nsh"
!include "LogicLib.nsh"
!include "FileFunc.nsh"
!include "x64.nsh"
!include "WinVer.nsh"

; Where Drydock is, or goes. An update never moves it: Claude's settings hold the path of Drydock.exe.
;
; The user may choose any folder, so nothing in here may take more away than Drydock put there: a folder that holds
; anything else is never taken for Drydock's (chooseHome), and a copy is removed by its own files (removeCopy).
!define HOME "$INSTDIR"
!define DEFAULT_HOME "$LOCALAPPDATA\Programs\${APP_FILENAME}"
; The copies beside it while one takes the other's place, by names that no folder of the user's has.
!define NEW "$INSTDIR.drydock-new"
!define OLD "$INSTDIR.drydock-old"
!define EXE "${PRODUCT_FILENAME}.exe"
; src/main/update.ts (installedAs) knows an installed copy by this file.
!define UNINSTALLER "Uninstall ${PRODUCT_FILENAME}.exe"
!define UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\${UNINSTALL_APP_KEY}"
!define LINK "$SMPROGRAMS\${SHORTCUT_NAME}.lnk"

!define SAY_RUNNING "Drydock is still running. Close all of its windows, then choose Retry."
!define SAY_SWAP "Drydock's folder is in use. Close Drydock and any window that shows its folder, then choose Retry."
!define SAY_NOT_EMPTY "There are other files in this folder and in a folder named Drydock inside it. Choose another folder."
!define SAY_NO_WRITE "Drydock can't be installed in this folder, because Windows doesn't allow writing there without an administrator. Choose another folder."
!define SAY_FAILED "Drydock couldn't be installed. The version you had is still there. Check that the disk has free space, then run this installer again."

Name "${PRODUCT_NAME}"
BrandingText "${PRODUCT_NAME} ${VERSION}"
RequestExecutionLevel user
ShowInstDetails nevershow
ShowUninstDetails nevershow
AllowSkipFiles off
; With this, Browse puts the folder's name after what is picked.
InstallDir "${DEFAULT_HOME}"

!define MUI_PAGE_CUSTOMFUNCTION_PRE folderPagePre
!define MUI_PAGE_CUSTOMFUNCTION_LEAVE folderPageLeave
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
; electron-builder's: the languages of its header.
!insertmacro addLangs

; Waits until Drydock.exe isn't in use: a program that runs can't be opened for writing. After an update the old copy is
; just closing. Drydock's windows are never closed from here, for one may hold unsaved work. The one thing ended is the
; helper that Claude Code runs from Drydock's folder, which has nothing of the user's and stays as long as Claude does.
!macro waitForDrydock un
  Function ${un}waitForDrydock
    StrCpy $R0 0
    ${DoWhile} ${FileExists} "${HOME}\${EXE}"
      ClearErrors
      FileOpen $R1 "${HOME}\${EXE}" a
      ${IfNot} ${Errors}
        FileClose $R1
        ${ExitDo}
      ${EndIf}
      ${If} $R0 = 6
        System::Call 'kernel32::SetEnvironmentVariable(t "DRYDOCK_HOME", t "${HOME}")'
        nsExec::Exec `"$SYSDIR\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -NonInteractive -Command "Get-CimInstance Win32_Process -Filter \"Name='${EXE}'\" | Where-Object { $$_.CommandLine -like '*drydock-mcp-app.cjs*' -and $$_.ExecutablePath -eq (Join-Path $$env:DRYDOCK_HOME '${EXE}') } | ForEach-Object { Stop-Process -Id $$_.ProcessId -Force }"`
        Pop $R2
      ${ElseIf} $R0 >= 30
        MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "${SAY_RUNNING}" /SD IDCANCEL IDRETRY again
        SetErrorLevel 2
        Quit
        again:
        StrCpy $R0 6
      ${EndIf}
      Sleep 500
      IntOp $R0 $R0 + 1
    ${Loop}
  FunctionEnd
!macroend
!insertmacro waitForDrydock ""
!insertmacro waitForDrydock "un."

; Renames a folder, and tries again for up to a minute: Windows holds a new Drydock.exe for a while to look through it, and until then
; its folder stays where it is. Sets the error flag when it never went.
!macro renameFolder FROM TO
  StrCpy $R5 0
  ${Do}
    ClearErrors
    Rename "${FROM}" "${TO}"
    ${IfNot} ${Errors}
      ${ExitDo}
    ${EndIf}
    IntOp $R5 $R5 + 1
    ${If} $R5 >= 60
      SetErrors
      ${ExitDo}
    ${EndIf}
    Sleep 1000
  ${Loop}
!macroend

; Takes the copy of Drydock in FOLDER away, and the folder where nothing else is in it. What the user put there stays.
!macro removeCopy FOLDER
  Delete "${FOLDER}\${EXE}"
  Delete "${FOLDER}\${UNINSTALLER}"
  Delete "${FOLDER}\*.dll"
  Delete "${FOLDER}\*.pak"
  Delete "${FOLDER}\*.bin"
  Delete "${FOLDER}\icudtl.dat"
  Delete "${FOLDER}\vk_swiftshader_icd.json"
  Delete "${FOLDER}\LICENSE.electron.txt"
  Delete "${FOLDER}\LICENSES.chromium.html"
  RMDir /r "${FOLDER}\locales"
  RMDir /r "${FOLDER}\resources"
  RMDir "${FOLDER}"
!macroend

; On the stack: a folder. Answers 1 when Drydock can have it: it isn't there, it is empty, or an installed Drydock is in it.
Function canHave
  Exch $0
  Push $1
  Push $2
  StrCpy $2 1
  ${If} ${FileExists} "$0\*.*"
  ${AndIfNot} ${FileExists} "$0\${UNINSTALLER}"
    FindFirst $1 $2 "$0\*.*"
    ${Do}
      ${If} $2 != "."
      ${AndIf} $2 != ".."
        ${ExitDo}
      ${EndIf}
      FindNext $1 $2
    ${Loop}
    FindClose $1
    ${If} $2 == ""
      StrCpy $2 1
    ${Else}
      StrCpy $2 0
    ${EndIf}
  ${EndIf}
  StrCpy $0 $2
  Pop $2
  Pop $1
  Exch $0
FunctionEnd

; Makes $INSTDIR a folder that Drydock can have: the chosen one, or Drydock in it. $R9: why not, empty when it is one.
Function chooseHome
  StrCpy $R9 ""
  StrLen $R8 $INSTDIR
  Push $INSTDIR
  Call canHave
  Pop $R7
  ; Never a whole drive.
  ${If} $R7 = 0
  ${OrIf} $R8 <= 3
    ${If} $R8 <= 3
      StrCpy $INSTDIR $INSTDIR 2
    ${EndIf}
    StrCpy $INSTDIR "$INSTDIR\${PRODUCT_FILENAME}"
    Push $INSTDIR
    Call canHave
    Pop $R7
    ${If} $R7 = 0
      StrCpy $R9 "${SAY_NOT_EMPTY}"
      Return
    ${EndIf}
  ${EndIf}
  ClearErrors
  CreateDirectory "${NEW}"
  ${If} ${Errors}
    StrCpy $R9 "${SAY_NO_WRITE}"
  ${Else}
    RMDir "${NEW}"
  ${EndIf}
FunctionEnd

; Whether Drydock is installed already: then it stays where it is, and nothing is asked.
Var Installed

Function folderPagePre
  ${If} $Installed = 1
    Abort
  ${EndIf}
FunctionEnd

Function folderPageLeave
  StrCpy $R6 $INSTDIR
  Call chooseHome
  ${If} $R9 != ""
    StrCpy $INSTDIR $R6
    MessageBox MB_OK|MB_ICONEXCLAMATION "$R9"
    Abort
  ${EndIf}
FunctionEnd

Function .onInit
  SetShellVarContext current
  SetRegView 64
  ; Where it is already, also when an installer was stopped between its two renames.
  StrCpy $Installed 0
  ReadRegStr $0 HKCU "${UNINSTALL_KEY}" "InstallLocation"
  ${If} $0 != ""
    ${If} ${FileExists} "$0\${EXE}"
    ${OrIf} ${FileExists} "$0.drydock-old\${EXE}"
      StrCpy $INSTDIR $0
      StrCpy $Installed 1
    ${EndIf}
  ${EndIf}
  ${IfNot} ${RunningX64}
  ${AndIfNot} ${IsNativeARM64}
    MessageBox MB_OK|MB_ICONSTOP "Drydock needs a 64-bit version of Windows." /SD IDOK
    Abort
  ${EndIf}
  ${IfNot} ${AtLeastWin10}
    MessageBox MB_OK|MB_ICONSTOP "Drydock needs Windows 10 or later." /SD IDOK
    Abort
  ${EndIf}
  ; One installer at a time; the second ends without a word.
  System::Call 'kernel32::CreateMutex(p 0, i 1, t "${APP_GUID}") p .r0 ?e'
  Pop $1
  ${If} $1 = 183
    Abort
  ${EndIf}
FunctionEnd

Section "install"
  SetAutoClose true
  ; Without its page the folder is looked at here: the default one, or that of /D.
  ${If} ${Silent}
  ${AndIf} $Installed = 0
    Call chooseHome
    ${If} $R9 != ""
      SetErrorLevel 2
      Quit
    ${EndIf}
  ${EndIf}
  Call waitForDrydock

  ; The new files go beside the old ones first and change places with them only when they are all there, so a full disk
  ; or a stop halfway leaves the version that was there.
  !insertmacro removeCopy "${NEW}"
  ; An installer stopped between its two renames left the only whole copy there. With Drydock in its place this does nothing.
  Rename "${OLD}" "${HOME}"
  !insertmacro removeCopy "${OLD}"
  ClearErrors
  SetOutPath "${NEW}"
  File /r "${PROJECT_DIR}\release\win-unpacked\*.*"
  WriteUninstaller "${NEW}\${UNINSTALLER}"
  ${If} ${Errors}
    Goto failed
  ${EndIf}
  ; Not in a folder that is about to be renamed.
  SetOutPath "$TEMP"
  ; Windows soon opens the new Drydock.exe to look through it. A rename that runs into that waits for a minute and a half, so it is given
  ; its time first, while the version that was there is still in its place.
  StrCpy $R5 0
  StrCpy $R6 0
  ${Do}
    Sleep 500
    IntOp $R5 $R5 + 1
    ClearErrors
    FileOpen $R1 "${NEW}\${EXE}" a
    ${If} ${Errors}
      StrCpy $R6 0
    ${Else}
      FileClose $R1
      IntOp $R6 $R6 + 1
    ${EndIf}
    ; Free for two seconds on end, or not within half a minute.
    ${If} $R6 >= 4
    ${OrIf} $R5 >= 60
      ${ExitDo}
    ${EndIf}
  ${Loop}
  ClearErrors

  swap:
  ${If} ${FileExists} "${HOME}\*.*"
    ClearErrors
    Rename "${HOME}" "${OLD}"
    ${If} ${Errors}
      MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "${SAY_SWAP}" /SD IDCANCEL IDRETRY swap
      Goto failed
    ${EndIf}
  ${EndIf}
  ClearErrors
  !insertmacro renameFolder "${NEW}" "${HOME}"
  ${If} ${Errors}
    !insertmacro renameFolder "${OLD}" "${HOME}"
    Goto failed
  ${EndIf}
  !insertmacro removeCopy "${OLD}"
  ; What else was in the folder is the user's, and goes back.
  ${If} ${FileExists} "${OLD}\*.*"
    FindFirst $R3 $R4 "${OLD}\*.*"
    ${DoWhile} $R4 != ""
      ${If} $R4 != "."
      ${AndIf} $R4 != ".."
        Rename "${OLD}\$R4" "${HOME}\$R4"
      ${EndIf}
      FindNext $R3 $R4
    ${Loop}
    FindClose $R3
    RMDir "${OLD}"
  ${EndIf}

  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayName" "${PRODUCT_NAME}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayIcon" "${HOME}\${EXE},0"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "Publisher" "${COMPANY_NAME}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "InstallLocation" "${HOME}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "UninstallString" '"${HOME}\${UNINSTALLER}"'
  WriteRegStr HKCU "${UNINSTALL_KEY}" "QuietUninstallString" '"${HOME}\${UNINSTALLER}" /S'
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoRepair" 1
  ${GetSize} "${HOME}" "/S=0K" $0 $1 $2
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "EstimatedSize" $0

  ; --updated comes from src/main/update.ts: a Start menu entry the user took away stays away.
  SetOutPath "${HOME}"
  ${GetParameters} $R0
  ClearErrors
  ${GetOptions} $R0 "--updated" $R1
  ${If} ${Errors}
  ${OrIf} ${FileExists} "${LINK}"
    CreateShortCut "${LINK}" "${HOME}\${EXE}"
  ${EndIf}

  ${IfNot} ${Silent}
    Exec '"${HOME}\${EXE}"'
  ${EndIf}
  Goto done

  failed:
  SetOutPath "$TEMP"
  !insertmacro removeCopy "${NEW}"
  MessageBox MB_OK|MB_ICONSTOP "${SAY_FAILED}" /SD IDOK
  SetErrorLevel 2
  Quit

  done:
SectionEnd

Function un.onInit
  SetShellVarContext current
  SetRegView 64
  ; It works in the folder that Drydock was installed in and nowhere else.
  ReadRegStr $0 HKCU "${UNINSTALL_KEY}" "InstallLocation"
  ${If} $INSTDIR != $0
    MessageBox MB_OK|MB_ICONSTOP "This uninstaller isn't in Drydock's own folder. Remove Drydock in the Windows settings, under Apps." /SD IDOK
    Abort
  ${EndIf}
FunctionEnd

; The settings folder (%APPDATA%\Drydock) stays: it holds recovery copies and the user's settings.
Section "un.install"
  SetAutoClose true
  Call un.waitForDrydock
  SetOutPath "$TEMP"
  !insertmacro removeCopy "${HOME}"
  Delete "${LINK}"
  DeleteRegKey HKCU "${UNINSTALL_KEY}"
SectionEnd
