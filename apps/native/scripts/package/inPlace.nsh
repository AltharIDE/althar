; How the installer puts Althar's files in place (installer.nsh): the new ones are unpacked beside the old, looked over and kept
; by the disk (altharUnpacked), and tried where they go over the Electron app (altharTried, in installer.nsh); then the old
; folder is renamed away and the new one to its place, and only then is the old one removed. A full disk, a power cut or an
; installer ended at any moment before leaves the Althar that was there, whole; after, the new one. Only between the two renames
; is neither in its place, and the next run then starts by putting the old one back.
;
; electron-builder's own runs the old version's uninstaller first, and copies the new files where they go after.

; What it left is written over: the Apps list's entry, the shortcuts and the links, as an update's uninstall leaves them be.
!macroundef uninstallOldVersion
!macro uninstallOldVersion ROOT_KEY
  StrCpy $R0 0
  ClearErrors
!macroend

; Leaves the Althar that was there as it was, says so where the person is looking, and opens it again where it was asked to be.
; An update asks for no window, so why is also left beside the updater's cache.
!macro altharLeft SAYS WHY
  CreateDirectory "$LOCALAPPDATA\althar-updater"
  FileOpen $R2 "$LOCALAPPDATA\althar-updater\not-installed.log" w
  FileWrite $R2 "Althar ${VERSION} wasn't put in $INSTDIR: ${WHY}$\r$\n"
  FileClose $R2
  SetOutPath "$PLUGINSDIR"
  RMDir /r "$INSTDIR.new"
  ; Only where it is empty, made for a first install.
  RMDir "$INSTDIR"
  MessageBox MB_OK|MB_ICONEXCLAMATION "${SAYS}" /SD IDOK
  ${if} ${isForceRun}
  ${andIf} ${FileExists} "$INSTDIR\${APP_EXECUTABLE_FILENAME}"
    Exec '"$INSTDIR\${APP_EXECUTABLE_FILENAME}"'
  ${endIf}
  SetErrorLevel 2
  Quit
!macroend

; Unpacks the new one beside the old, whole and kept by the disk.
!macro altharUnpacked
  ${if} ${isUpdated}
  ${andIfNot} ${Silent}
    ; electron-builder's own window, which says "Installing, please wait".
    FindWindow $0 "#32770" "" $hwndparent
    FindWindow $0 "#32770" "" $hwndparent $0
    GetDlgItem $1 $0 1000
    SendMessage $1 ${WM_SETTEXT} 0 "STR:Updating ${PRODUCT_NAME}. It opens by itself."
    ; And under it which folder it is at.
    GetDlgItem $1 $0 1003
    ShowWindow $1 ${SW_HIDE}
  ${endIf}

  ; A folder a process works in can't be renamed, and this one's was $INSTDIR.
  SetOutPath "$PLUGINSDIR"
  ${ifNot} ${FileExists} "$INSTDIR\${APP_EXECUTABLE_FILENAME}"
  ${andIf} ${FileExists} "$INSTDIR.old\${APP_EXECUTABLE_FILENAME}"
    RMDir "$INSTDIR"
    Rename "$INSTDIR.old" "$INSTDIR"
  ${endIf}
  RMDir /r "$INSTDIR.old"
  RMDir /r "$INSTDIR.new"

  !ifdef COMPRESS
    SetCompress off
  !endif
  File "/oname=$PLUGINSDIR\app.${COMPRESSION_METHOD}" "${APP_64}"
  !ifdef COMPRESS
    SetCompress "${COMPRESS}"
  !endif
  SetOutPath "$INSTDIR.new"
  !ifdef ZIP_COMPRESSION
    nsisunz::Unzip "$PLUGINSDIR\app.zip" "$INSTDIR.new"
    Pop $R0
  !else
    Nsis7z::Extract "$PLUGINSDIR\app.7z"
  !endif
  SetOutPath "$PLUGINSDIR"
  Delete "$PLUGINSDIR\app.${COMPRESSION_METHOD}"

  ; Neither says what it couldn't write, as on a full disk: what is there is weighed against what was packed, in KB.
  ${GetSize} "$INSTDIR.new" "/S=0K" $0 $1 $2
  IntOp $3 $0 - ${ESTIMATED_SIZE}
  ${if} $3 < -1
  ${orIf} $3 > 1
  ${orIfNot} ${FileExists} "$INSTDIR.new\${APP_EXECUTABLE_FILENAME}"
    !insertmacro altharLeft "$(decompressionFailed)" "$0 KB of ${ESTIMATED_SIZE} came out of it, in $1 files"
  ${endIf}
  ClearErrors
  File "/oname=$INSTDIR.new\${UNINSTALL_FILENAME}" "${UNINSTALLER_OUT_FILE}"
  ${if} ${Errors}
    !insertmacro altharLeft "$(decompressionFailed)" "its uninstaller couldn't be written"
  ${endIf}
  ${Locate} "$INSTDIR.new" "/L=F" "altharKept"
!macroend

!macroundef extractEmbeddedAppPackage
!macro extractEmbeddedAppPackage
  ; It was made the folder to work in again, which can't be renamed then.
  SetOutPath "$PLUGINSDIR"

  ; Something may still have a file open for a moment: what of Althar's is ending, or a scanner.
  StrCpy $R1 0
  ${do}
    ClearErrors
    ${if} ${FileExists} "$INSTDIR\*.*"
      Rename "$INSTDIR" "$INSTDIR.old"
    ${endIf}
    ${ifNot} ${Errors}
      Rename "$INSTDIR.new" "$INSTDIR"
      ${ifNot} ${Errors}
        ${exitDo}
      ${endIf}
      Rename "$INSTDIR.old" "$INSTDIR"
    ${endIf}
    IntOp $R1 $R1 + 1
    ${if} $R1 > 60
      !insertmacro altharLeft "$(appCannotBeClosed)" "something holds the folder"
    ${endIf}
    ; Or Althar, opened once more since it was looked for, though its window says it is updating.
    ${if} ${isUpdated}
    ${andIf} ${isForceRun}
      !insertmacro KILL_PROCESS "${APP_EXECUTABLE_FILENAME}" 1
    ${endIf}
    Sleep 500
  ${loop}
  ; What of Althar's has just ended may hold a file of it a moment more; left, it is there until the next update.
  StrCpy $R1 0
  ${do}
    RMDir /r "$INSTDIR.old"
    ${ifNot} ${FileExists} "$INSTDIR.old\*.*"
      ${exitDo}
    ${endIf}
    IntOp $R1 $R1 + 1
    ${if} $R1 > 20
      ${exitDo}
    ${endIf}
    Sleep 250
  ${loop}
  ClearErrors

  SetOutPath "$INSTDIR"
  !ifdef UNINSTALLER_ICON
    File /oname=uninstallerIcon.ico "${UNINSTALLER_ICON}"
  !endif
!macroend
