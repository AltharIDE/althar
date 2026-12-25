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
; Both updaters start it silent. Where the person asked for Althar again (Restart), it shows its window all the same, from the
; moment the old one's is gone until the new one opens: with nothing on the screen they would think Althar gone.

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
  !insertmacro _CHECK_APP_RUNNING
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

; An update put in as Althar was quit shows nothing, so the person may have opened Althar again meanwhile: it isn't closed under
; them, and the update goes in the next time it is quit.
!macro altharPutOff
  ${if} ${isUpdated}
  ${andIfNot} ${isForceRun}
    nsExec::Exec `"$PowerShellPath" -NoProfile -NonInteractive -C "if (Get-Process | ? {$$_.MainWindowHandle -ne 0 -and $$_.Path -and $$_.Path.StartsWith('$INSTDIR\', 'CurrentCultureIgnoreCase')}) { exit 0 } else { exit 1 }"`
    Pop $R1
    ${if} $R1 == "0"
      RMDir /r "$INSTDIR.new"
      SetErrorLevel 0
      Quit
    ${endIf}
  ${endIf}
!macroend

!macro customInit
  ${if} ${isUpdated}
  ${andIf} ${isForceRun}
    SetSilent normal
  ${endIf}
!macroend
