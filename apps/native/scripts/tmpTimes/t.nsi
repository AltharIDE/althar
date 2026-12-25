Unicode true
!include LogicLib.nsh
!include FileFunc.nsh
RequestExecutionLevel user
SilentInstall silent
OutFile "t.exe"
Var how
Var to
!macro go
  InitPluginsDir
  SetOutPath "$to"
  System::Call 'kernel32::GetTickCount()i.r1'
  Nsis7z::Extract "$EXEDIR\app.7z"
  System::Call 'kernel32::GetTickCount()i.r2'
  IntOp $3 $2 - $1
  FileOpen $4 "$EXEDIR\said.txt" a
  FileSeek $4 0 END
  FileWrite $4 "$how $to: $3 ms$\r$\n"
  FileClose $4
!macroend
Function .onInit
  ${GetParameters} $0
  ${GetOptions} $0 "/how=" $how
  ${GetOptions} $0 "/to=" $to
  ${if} $how == "init"
    !insertmacro go
    Quit
  ${endIf}
  ${if} $how == "shown"
    SetSilent normal
  ${endIf}
FunctionEnd
Page instfiles
Section
  SetDetailsPrint none
  !insertmacro go
  Quit
SectionEnd
