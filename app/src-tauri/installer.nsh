; Clears what can be rebuilt, so that uninstalling leaves no junk behind.
; Settings and downloaded music stay unless "delete app data" is ticked.
!macro NSIS_HOOK_POSTUNINSTALL
  ${If} $UpdateMode <> 1
    Push $0
    Push $1

    SetShellVarContext current
    RmDir /r "$LOCALAPPDATA\${BUNDLEID}"

    ; Work folders of renders that were cut short.
    FindFirst $0 $1 "$TEMP\goodbits-*"
    ${DoWhile} $1 != ""
      ${If} ${FileExists} "$TEMP\$1\*.*"
        RmDir /r "$TEMP\$1"
      ${EndIf}
      FindNext $0 $1
    ${Loop}
    FindClose $0

    Pop $1
    Pop $0
  ${EndIf}
!macroend
