; Emuterra — the Windows installer (NSIS 3).
;
; Installs per user into `%LOCALAPPDATA%\Programs\emuterra` without
; administrator rights; `/ALLUSERS` installs for every user and asks for them.
; `/S` is silent. Uninstalling keeps settings, bookmarks, the vault and
; `known_hosts`; only `/PURGE` removes them.
;
; `ci/package-windows.sh` stages this script beside the binaries, the notices
; and `LICENSE.txt` and runs `makensis` there, so every path is relative. It exits
; **77** (skipped) when `makensis` is absent. `ci/package_test.py` checks this
; file's text, and `ci/verify-release.sh` builds and runs the installer.

Unicode true

!include "MUI2.nsh"
!include "FileFunc.nsh"
!include "LogicLib.nsh"
; The UAC plug-in is **optional**: Debian/Ubuntu's `nsis` does not ship it, and
; it is deprecated upstream. The default install is per-user and needs no
; elevation at all; only `/ALLUSERS` needs the elevated token, and the script
; checks that with the standard `UserInfo` plug-in when `UAC.nsh` is absent.
!ifdef HAVE_UAC
!include "UAC.nsh"
!endif

; The version and the output name are **given by the packaging script** and are
; not written here: a version inside a script is a version that is wrong the
; day the release is cut.
!ifndef VERSION
  !define VERSION "0.0.0-dev"
!endif
!ifndef OUTFILE
  !define OUTFILE "emuterra-${VERSION}-setup.exe"
!endif

; `VIProductVersion` wants four numbers and the version is a **string** here.
!ifndef VERSION_NUM
  !define VERSION_NUM "0.0.0.0"
!endif

!define PRODUCT_NAME "Emuterra"
!define PUBLISHER "Emuterra"
!define UNINST_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\emuterra"

; The **data** directory: the settings, the bookmarks, the vault, the presets
; and the layout. It is `%APPDATA%\emuterra` because that is where the
; program's own `Paths::installed()` puts them on Windows (`dirs::config_dir()`
; is the roaming application data), and the uninstaller must name **the same**
; path the program uses — two paths are two answers to "where is my data".
!define DATA_DIR "$APPDATA\emuterra"

Name "${PRODUCT_NAME}"
OutFile "${OUTFILE}"
Icon "app.ico"
UninstallIcon "app.ico"
InstallDir "$LOCALAPPDATA\Programs\emuterra"
InstallDirRegKey HKCU "Software\emuterra" "InstallDir"
RequestExecutionLevel user
ShowInstDetails show
ShowUninstDetails show
SetCompressor /SOLID lzma
SetCompressorDictSize 32

; A double-click shows the wizard: the licence, the folder, the progress and the
; finish page. `/S` is NSIS's own switch for a silent install or uninstall.

!define MUI_ABORTWARNING
!define MUI_FINISHPAGE_RUN "$INSTDIR\emuterra-gui.exe"
!define MUI_FINISHPAGE_RUN_TEXT "Start Emuterra"

!insertmacro MUI_PAGE_LICENSE "LICENSE.txt"
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH

!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES

!insertmacro MUI_LANGUAGE "English"

Var AllUsersMode
Var PurgeMode
Var ArgLine
Var ElevatedResult

; ## The two command-line switches
;
; `/ALLUSERS` — install for every user of the machine (into `%ProgramFiles%`)
;   and ask for the rights that needs.
; `/PURGE` — the **uninstaller** removes the data directory as well. It is the
;   only way anything of the person's is deleted, and it is spelled out on the
;   uninstaller's confirmation page.
;
; `GetOptions` sets the error flag when a switch is not there, and that flag is
; the answer: the value of a bare switch is empty.

Function .onInit
  StrCpy $AllUsersMode 0

  ${GetParameters} $ArgLine
  ClearErrors
  ${GetOptions} $ArgLine "/ALLUSERS" $R0
  ${IfNot} ${Errors}
    StrCpy $AllUsersMode 1
  ${EndIf}

  ${If} $AllUsersMode == 1
    ; The per-machine install writes into `%ProgramFiles%`, which needs
    ; administrator rights. The installer asks for them **once**, through the
    ; UAC plugin, and the elevated copy carries the same switch on, so the
    ; second run is the one that installs.
    SetShellVarContext all
!ifdef HAVE_UAC
    ${IfNot} ${AtLeastAdmin}
      UAC::RunElevated '"$ExePath" /ALLUSERS' $ElevatedResult
      ${If} $ElevatedResult != "success"
        MessageBox MB_ICONSTOP|MB_OK "${PRODUCT_NAME}: the per-machine install needs administrator rights and they were not given. Run this installer from an administrator prompt, or install for yourself without /ALLUSERS." /SD IDOK
        Abort
      ${EndIf}
      ; The elevated copy is doing the work now; this one stops.
      Abort
    ${EndIf}
!else
    ; No UAC plug-in in this build: the person can still run the installer
    ; from an administrator prompt, so the token is checked, not the tool.
    UserInfo::GetAccountType
    Pop $9
    ${If} $9 != "Admin"
      MessageBox MB_ICONSTOP|MB_OK "${PRODUCT_NAME}: the per-machine install needs administrator rights. This installer was built without the UAC plug-in, so it cannot ask for them: run it from an administrator prompt, or install for yourself without /ALLUSERS." /SD IDOK
      Abort
    ${EndIf}
!endif
    ; `$PROGRAMFILES64` exists only in a 64-bit installer, and this script is
    ; compiled for both. The 32-bit build falls back to `$PROGRAMFILES`.
    ${If} $PROGRAMFILES64 == ""
      StrCpy $INSTDIR "$PROGRAMFILES\emuterra"
    ${Else}
      StrCpy $INSTDIR "$PROGRAMFILES64\emuterra"
    ${EndIf}
  ${Else}
    SetShellVarContext current
  ${EndIf}
FunctionEnd

; ## The program
Section "Emuterra (required)" SecProgram
  SetOutPath "$INSTDIR"

  ; The two binaries. The **window** is `emuterra-gui.exe` and the command line
  ; is `emt.exe`; the release names them the same way (`ci/package.sh`).
  File "emuterra-gui.exe"
  File "emt.exe"

  ; The licence and the notices. A licence obligation asks for the **text**.
  File "LICENSE.txt"
  File "THIRD-PARTY-NOTICES.txt"

  ; A short note beside the program: what a portable copy is, and where the
  ; data lives. It is the one file a person reads when something is not where
  ; they expect it.
  File "README.txt"

  WriteUninstaller "$INSTDIR\uninstall.exe"

  ; The **Start menu**: a folder with the window and the command line.
  ;
  ; Both entries point at the **launcher** (`emt.exe`), and the window's
  ; entry asks it for `launch`: the launcher swaps a staged update in and
  ; arms the rollback **before** the window starts, so the program a person
  ; starts from the Start menu is the program that was just updated. The
  ; command line's entry is the same program without the argument — the
  ; command line is the command line.
  CreateDirectory "$SMPROGRAMS\emuterra"
  CreateShortCut "$SMPROGRAMS\emuterra\Emuterra.lnk" "$INSTDIR\emt.exe" "launch"
  CreateShortCut "$SMPROGRAMS\emuterra\Emuterra (command line).lnk" "$INSTDIR\emt.exe"

  ; The **Add/Remove Programs** entry. `QuietUninstallString` is what a silent
  ; uninstall runs; a person who uninstalls from the control panel gets the
  ; uninstaller's own confirmation page.
  WriteRegStr SHCTX "${UNINST_KEY}" "DisplayName" "${PRODUCT_NAME}"
  WriteRegStr SHCTX "${UNINST_KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr SHCTX "${UNINST_KEY}" "Publisher" "${PUBLISHER}"
  WriteRegStr SHCTX "${UNINST_KEY}" "DisplayIcon" "$INSTDIR\emuterra-gui.exe"
  WriteRegStr SHCTX "${UNINST_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr SHCTX "${UNINST_KEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr SHCTX "${UNINST_KEY}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegStr SHCTX "${UNINST_KEY}" "NoModify" "1"
  WriteRegStr SHCTX "${UNINST_KEY}" "NoRepair" "1"
  WriteRegDWord SHCTX "${UNINST_KEY}" "EstimatedSize" 0

  ; Where the program was installed — so the next run of the installer offers
  ; the same place again.
  WriteRegStr SHCTX "Software\emuterra" "InstallDir" "$INSTDIR"
  ; Whether this was a per-machine install, so the uninstaller knows which
  ; context `SHCTX` must point at (NSIS has no variable root key).
  WriteRegStr SHCTX "Software\emuterra" "AllUsers" "$AllUsersMode"
SectionEnd

; ## The uninstaller
;
; The **data is not ours to delete**. The settings, the bookmarks, the vault
; and the presets stay where they are unless `/PURGE` is given, and the
; `known_hosts` file is never touched at all — it is the person's file and
; the program only ever **appended** a line to it.
;
; The confirmation page says this, so the person knows before they click.
Section "Uninstall"
  ; `SHCTX` follows the shell context, so the uninstaller has to set the same
  ; one the installer used: the marker says whether this was `/ALLUSERS`.
  ClearErrors
  ReadRegStr $0 HKCU "Software\emuterra" "AllUsers"
  ${If} $0 == ""
    ReadRegStr $0 HKLM "Software\emuterra" "AllUsers"
  ${EndIf}
  ${If} $0 == "1"
    SetShellVarContext all
  ${Else}
    SetShellVarContext current
  ${EndIf}
  ${GetParameters} $ArgLine
  StrCpy $PurgeMode 0
  ClearErrors
  ${GetOptions} $ArgLine "/PURGE" $R0
  ${IfNot} ${Errors}
    StrCpy $PurgeMode 1
  ${EndIf}

  Delete "$SMPROGRAMS\emuterra\Emuterra.lnk"
  Delete "$SMPROGRAMS\emuterra\Emuterra (command line).lnk"
  RMDir "$SMPROGRAMS\emuterra"

  ; Exactly the files the installer wrote. The directory goes only when nothing
  ; else is in it.
  Delete "$INSTDIR\emuterra-gui.exe"
  Delete "$INSTDIR\emt.exe"
  Delete "$INSTDIR\LICENSE.txt"
  Delete "$INSTDIR\THIRD-PARTY-NOTICES.txt"
  Delete "$INSTDIR\README.txt"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"

  DeleteRegKey SHCTX "${UNINST_KEY}"
  DeleteRegKey SHCTX "Software\emuterra"

  ${If} $PurgeMode == 1
    ; The **only** deletion of the person's own files in this script, and it
    ; happens only when the person asked for it by name.
    ; `$APPDATA` is the shared folder in the all-users context, and the data is
    ; always the user's own.
    SetShellVarContext current
    RMDir /r "${DATA_DIR}"
  ${EndIf}
SectionEnd
