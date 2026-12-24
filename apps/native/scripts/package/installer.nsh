; What the native app's Windows installer does beyond electron-builder's own (package.ts, nsis.include): what the Electron
; app's does, and a trial before it takes the Electron app away.
;
; Run by the Electron app's updater, over the Electron app, it unpacks the new one to a folder of its own and runs it with
; --althar-trial, by which it opens a window nobody sees and ends (crates/app/src/trial.rs). Where that can't open here, the
; Electron app is left as it is, and opened again where it was asked to be; and word is left beside the updater's cache, so
; that it leaves this version alone and says so in a crash report (apps/desktop/src/main/updates/trial.ts). 75 is a computer
; too slow to say, and "timeout" the same: nothing is left, and it is tried again the next time. An installer the person
; opens themselves installs, as they asked it to.

!include "${__FILEDIR__}\..\..\..\desktop\resources\installer.nsh"

; Its files put in place in one step (inPlace.nsh), in place of electron-builder's: those take the old ones away first. Its
; own macros are defined only once its section has begun, so they are replaced in the first of its steps that asks for one.
!define ALTHAR_IN_PLACE "${__FILEDIR__}\inPlace.nsh"
!include "getProcessInfo.nsh"
Var pid
!macro customCheckAppRunning
  !insertmacro IS_POWERSHELL_AVAILABLE
  !insertmacro _CHECK_APP_RUNNING
  !ifndef BUILD_UNINSTALLER
    !include "${ALTHAR_IN_PLACE}"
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

!macro customInit
  ${if} ${isUpdated}
  ${andIf} ${FileExists} "$INSTDIR\resources\app\package.json"
    InitPluginsDir
    CreateDirectory "$PLUGINSDIR\trial"
    ; The app's own archive, which NSIS keeps once however many times it is named.
    File "/oname=$PLUGINSDIR\trial.${COMPRESSION_METHOD}" "${APP_64}"
    ClearErrors
    !ifdef ZIP_COMPRESSION
      nsisunz::Unzip "$PLUGINSDIR\trial.zip" "$PLUGINSDIR\trial"
      Pop $R0
    !else
      Push $OUTDIR
      SetOutPath "$PLUGINSDIR\trial"
      Nsis7z::Extract "$PLUGINSDIR\trial.7z"
      Pop $R0
      SetOutPath $R0
    !endif
    Delete "$PLUGINSDIR\trial.${COMPRESSION_METHOD}"

    ; Not unpacked, as on a full disk, it says nothing of whether it opens, and wouldn't install either.
    StrCpy $R1 "75"
    ${if} ${FileExists} "$PLUGINSDIR\trial\${APP_EXECUTABLE_FILENAME}"
      nsExec::Exec /TIMEOUT=150000 '"$PLUGINSDIR\trial\${APP_EXECUTABLE_FILENAME}" --althar-trial'
      Pop $R1
    ${endIf}
    RMDir /r "$PLUGINSDIR\trial"

    ${if} $R1 != "0"
      ${if} $R1 != "75"
      ${andIf} $R1 != "timeout"
        CreateDirectory "$LOCALAPPDATA\althar-updater"
        FileOpen $R2 "$LOCALAPPDATA\althar-updater\cant-open-${VERSION}" w
        FileWrite $R2 "$R1"
        FileClose $R2
      ${endIf}
      ${if} ${isForceRun}
        Exec '"$INSTDIR\${APP_EXECUTABLE_FILENAME}"'
      ${endIf}
      SetErrorLevel 0
      Quit
    ${endIf}
  ${endIf}
!macroend
