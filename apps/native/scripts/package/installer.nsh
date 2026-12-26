; What the native app's Windows installer does beyond electron-builder's own (package.ts, nsis.include): what the Electron
; app's does, and a trial before it takes the Electron app away.
;
; Everything it can do beforehand it does while the Althar that is there is still whole and may still be opened: it unpacks the
; new one beside it (inPlace.nsh), once, and only then has the old one end and trades the two, which takes a moment.
;
; Run by the Electron app's updater, over the Electron app, it first runs the new one from there with --althar-trial, by which
; it opens a window nobody sees and ends (crates/app/src/trial.rs). Where that can't open here, the Electron app is left as it
; is, and opened again where it was asked to be; and word is left beside the updater's cache, so that it leaves this version
; alone and says so in a crash report (apps/desktop/src/main/updates/trial.ts). 75 is a computer too slow to say, and "timeout"
; the same: nothing is left, and it is tried again the next time. An installer the person opens themselves installs, as they
; asked it to.
;
; At a Restart its window is on the screen all through, as the Electron app's is (its customInit).

!include "${__FILEDIR__}\..\..\..\desktop\resources\installer.nsh"

; Its files put in place in one step (inPlace.nsh), in place of electron-builder's: those take the old ones away first. Its
; own macros are defined only once its section has begun, so they are replaced in the first of its steps that asks for one.
!define ALTHAR_IN_PLACE "${__FILEDIR__}\inPlace.nsh"
!include "getProcessInfo.nsh"
Var pid
!macro customCheckAppRunning
  !insertmacro IS_POWERSHELL_AVAILABLE
  !ifndef BUILD_UNINSTALLER
    !include "${ALTHAR_IN_PLACE}"
    !insertmacro altharUnpacked
    !insertmacro altharTried
    !insertmacro altharPutOff
  !endif
  !ifndef BUILD_UNINSTALLER
    ${if} ${isUpdated}
    ${andIf} ${isForceRun}
      !insertmacro altharEnded
    ${else}
      !insertmacro _CHECK_APP_RUNNING
    ${endIf}
  !else
    !insertmacro _CHECK_APP_RUNNING
  !endif
!macroend

!ifndef BUILD_UNINSTALLER
  !include "LogicLib.nsh"
  !include "FileFunc.nsh"
  ; electron-builder's own way to run the last version's uninstaller, asked for no more.
  !pragma warning disable 6010
  ; Has the disk itself keep a file `Locate` found: a rename outlasts a power cut before what was written to the file does.
  Function altharKept
    ClearErrors
    FileOpen $R2 "$R9" a
    ${ifNot} ${Errors}
      System::Call 'kernel32::FlushFileBuffers(p R2)'
      FileClose $R2
    ${endIf}
    ClearErrors
    Push ""
  FunctionEnd
!endif

; Tries the new one where it goes over the Electron app, and leaves that one be where it can't open.
!macro altharTried
  ${if} ${isUpdated}
  ${andIf} ${FileExists} "$INSTDIR\resources\app\package.json"
    nsExec::Exec /TIMEOUT=150000 '"$INSTDIR.new\${APP_EXECUTABLE_FILENAME}" --althar-trial'
    Pop $R1
    ${if} $R1 != "0"
      ${if} $R1 != "75"
      ${andIf} $R1 != "timeout"
        CreateDirectory "$LOCALAPPDATA\althar-updater"
        FileOpen $R2 "$LOCALAPPDATA\althar-updater\cant-open-${VERSION}" w
        FileWrite $R2 "$R1"
        FileClose $R2
      ${endIf}
      RMDir /r "$INSTDIR.new"
      ${if} ${isForceRun}
        Exec '"$INSTDIR\${APP_EXECUTABLE_FILENAME}"'
      ${endIf}
      SetErrorLevel 0
      Quit
    ${endIf}
  ${endIf}
!macroend

; At a Restart Althar is ended, and once more where it was opened again meanwhile: electron-builder's own asks the person to close
; it by hand after its second try, and waits for as long as they don't. One opened later still is ended as the two are traded
; (inPlace.nsh), which says so where it can't be.
!macro altharEnded
  ${GetProcessInfo} 0 $pid $1 $2 $3 $4
  ; It is quitting by itself.
  Sleep 300
  !insertmacro FIND_PROCESS "${APP_EXECUTABLE_FILENAME}" $R0
  ${if} $R0 == 0
    Sleep 1000
    StrCpy $R1 0
    ${do}
      !insertmacro KILL_PROCESS "${APP_EXECUTABLE_FILENAME}" 1
      !insertmacro FIND_PROCESS "${APP_EXECUTABLE_FILENAME}" $R0
      IntOp $R1 $R1 + 1
      ${if} $R0 != 0
      ${orIf} $R1 > 4
        ${exitDo}
      ${endIf}
      Sleep 500
    ${loop}
  ${endIf}
!macroend

; An update put in as Althar was quit shows nothing, so the person may have opened Althar again meanwhile: it isn't closed under
; them, and the update goes in the next time it is quit. Get-Process alone gives no path: this PowerShell is a 32-bit one.
!macro altharPutOff
  ${if} ${isUpdated}
  ${andIfNot} ${isForceRun}
    nsExec::Exec `"$PowerShellPath" -NoProfile -NonInteractive -C "if (Get-CimInstance -ClassName Win32_Process | ? {$$_.Path -and $$_.Path.StartsWith('$INSTDIR\', 'CurrentCultureIgnoreCase') -and (Get-Process -Id $$_.ProcessId -ErrorAction SilentlyContinue).MainWindowHandle}) { exit 0 } else { exit 1 }"`
    Pop $R1
    ${if} $R1 == "0"
      RMDir /r "$INSTDIR.new"
      SetErrorLevel 0
      Quit
    ${endIf}
  ${endIf}
!macroend
