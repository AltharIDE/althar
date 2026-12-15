; What Althar's Windows installer does beyond electron-builder's own (scripts/package.ts, nsis.include).
;
; Links that open Althar (althar://, the phone app's scheme too: src/main/windows/appLinks.ts): Windows learns the scheme
; as Althar is installed, for the person alone, the same keys the app writes as it starts (Electron's
; setAsDefaultProtocolClient), so a link opens it before its first launch. Uninstalled, Windows forgets it, so a link
; doesn't name an Althar.exe that's gone; updated, it keeps it, as the uninstall of the version before is followed by
; this install.

!macro customInstall
  WriteRegStr HKCU "Software\Classes\althar" "" "URL:althar"
  WriteRegStr HKCU "Software\Classes\althar" "URL Protocol" ""
  WriteRegStr HKCU "Software\Classes\althar\shell\open\command" "" '"$INSTDIR\${APP_EXECUTABLE_FILENAME}" "%1"'
!macroend

!macro customUnInstall
  ${ifNot} ${isUpdated}
    DeleteRegKey HKCU "Software\Classes\althar"
  ${endIf}
!macroend
