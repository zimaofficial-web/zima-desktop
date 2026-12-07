; Zima installer hooks (Tauri NSIS).
;
; Zima hides the Windows taskbar while it runs and puts it back when it quits. When the uninstaller (or an update)
; closes Zima by force, Zima and its guardian are both stopped and nothing puts it back: the taskbar stayed hidden,
; or on auto-hide, after Zima was removed. So: close Zima, then run `zima --restore-taskbar`, which shows every
; taskbar again and restores Windows' auto-hide setting as it was before Zima.

!macro ZIMA_RESTORE_TASKBAR
  nsExec::Exec 'taskkill /IM "${MAINBINARYNAME}.exe" /F'
  Sleep 600
  IfFileExists "$INSTDIR\${MAINBINARYNAME}.exe" 0 +2
    nsExec::Exec '"$INSTDIR\${MAINBINARYNAME}.exe" --restore-taskbar'
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  !insertmacro ZIMA_RESTORE_TASKBAR
!macroend

; Not on install / update: the Zima being replaced may predate --restore-taskbar (it would just start). The new Zima
; repairs the taskbar itself on its first start (taskbar::init reads the saved state).
