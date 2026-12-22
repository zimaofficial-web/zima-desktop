; Zima installer hooks (Tauri NSIS).
;
; Removing Zima puts Windows back as it was before it: taskbar, wallpaper, lock screen, desktop icons (`zima --leave`),
; then deletes Zima's own settings unless the user keeps them.
;
; The same uninstaller also runs when a newer setup.exe replaces an installed Zima: with /UPDATE, or, when the user picks
; « uninstall before installing », in place, from the install folder ($EXEDIR = $INSTDIR; a real uninstall runs from a
; copy in the temp folder). Then only the taskbar comes back (`zima --restore-taskbar`: closed by force, Zima and its
; guardian can't do it), and settings, wallpaper and desktop stay for the new version. Ticking « Delete the application
; data » there means a full removal after all.

Var ZimaLeaves

!macro NSIS_HOOK_PREUNINSTALL
  StrCpy $ZimaLeaves 1
  ${If} $EXEDIR == $INSTDIR
  ${AndIf} $DeleteAppDataCheckboxState <> 1
    StrCpy $ZimaLeaves 0
  ${EndIf}
  ${If} $UpdateMode = 1
    StrCpy $ZimaLeaves 0
  ${EndIf}

  ; Asked before anything is touched. Silent (/S): the settings are kept.
  ${If} $ZimaLeaves = 1
  ${AndIf} $DeleteAppDataCheckboxState <> 1
    MessageBox MB_YESNO|MB_ICONQUESTION "Windows will go back to how it was before Zima: your wallpaper, lock screen, taskbar and desktop icons.$\r$\n$\r$\nAlso delete your Zima settings, Looks, notes and saved sign-ins?$\r$\n$\r$\nChoose No only if you plan to install Zima again." /SD IDNO IDNO +2
    StrCpy $DeleteAppDataCheckboxState 1
  ${EndIf}

  nsExec::Exec 'taskkill /IM "${MAINBINARYNAME}.exe" /F'
  Pop $0
  Sleep 600
  ${If} ${FileExists} "$INSTDIR\${MAINBINARYNAME}.exe"
    ${If} $ZimaLeaves = 1
      nsExec::Exec '"$INSTDIR\${MAINBINARYNAME}.exe" --leave'
    ${Else}
      nsExec::Exec '"$INSTDIR\${MAINBINARYNAME}.exe" --restore-taskbar'
    ${EndIf}
    Pop $0
  ${EndIf}
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  ${If} $ZimaLeaves = 1
  ${AndIf} $DeleteAppDataCheckboxState = 1
    SetShellVarContext current
    RMDir /r "$APPDATA\zima"
  ${EndIf}
!macroend

; Not on install / update: the new Zima repairs the taskbar itself on its first start (taskbar::init reads the saved
; state).

; Installed from a downloaded setup.exe, the program can carry Windows' « came from the internet » mark: then every
; start with Windows stops on « Open File - Security Warning » and Zima only runs once it is approved by a click.
; The user already chose to install it: drop the mark from the installed program (an empty result when there is none).
!macro NSIS_HOOK_POSTINSTALL
  Delete "$INSTDIR\${MAINBINARYNAME}.exe:Zone.Identifier"
!macroend
