; WACH installer hooks (bundle > windows > nsis > installerHooks).
;
; WACH registers itself for WhatsApp links (whatsapp:, what wa.me pages hand
; to a desktop app) when it starts; see platform.rs, register_links. Remove
; that again on a real uninstall: never during an update (the updated WACH
; keeps using it), and only what still points at this install.
; (The start-with-Windows entry is already removed by Tauri's own script.)

!macro NSIS_HOOK_POSTUNINSTALL
  ${If} $UpdateMode <> 1
    ReadRegStr $R0 HKCU "Software\Classes\whatsapp\shell\open\command" ""
    ${If} $R0 == "$\"$INSTDIR\${MAINBINARYNAME}.exe$\" $\"%1$\""
      DeleteRegKey HKCU "Software\Classes\whatsapp"
    ${EndIf}
    ReadRegStr $R0 HKCU "Software\Classes\WACH.Url.whatsapp\shell\open\command" ""
    ${If} $R0 == "$\"$INSTDIR\${MAINBINARYNAME}.exe$\" $\"%1$\""
      DeleteRegKey HKCU "Software\Classes\WACH.Url.whatsapp"
      DeleteRegKey HKCU "Software\app.wach.desktop"
      DeleteRegValue HKCU "Software\RegisteredApplications" "WACH"
    ${EndIf}
  ${EndIf}
!macroend
