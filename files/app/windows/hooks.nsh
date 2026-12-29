; "Open in Zima Files" for folders and drives, for this person only. Nothing else in Windows is changed.
!macro ZF_VERB KEY ARG
  WriteRegStr HKCU "Software\Classes\${KEY}\shell\ZimaFiles" "" "Open in Zima Files"
  WriteRegStr HKCU "Software\Classes\${KEY}\shell\ZimaFiles" "Icon" '"$INSTDIR\zima-files.exe"'
  WriteRegStr HKCU "Software\Classes\${KEY}\shell\ZimaFiles\command" "" '"$INSTDIR\zima-files.exe" "${ARG}"'
!macroend
; Takes the entry away, and gives folders back to Windows if Zima Files was chosen to open them.
!macro ZF_GONE KEY
  DeleteRegKey HKCU "Software\Classes\${KEY}\shell\ZimaFiles"
  ReadRegStr $0 HKCU "Software\Classes\${KEY}\shell" ""
  ${If} $0 == "ZimaFiles"
    DeleteRegValue HKCU "Software\Classes\${KEY}\shell" ""
  ${EndIf}
  DeleteRegKey /ifempty HKCU "Software\Classes\${KEY}\shell"
  DeleteRegKey /ifempty HKCU "Software\Classes\${KEY}"
!macroend

!macro NSIS_HOOK_POSTINSTALL
  !insertmacro ZF_VERB "Directory" "%1"
  !insertmacro ZF_VERB "Drive" "%1"
  !insertmacro ZF_VERB "Directory\Background" "%V"
!macroend

; Also runs when a newer version replaces this one: then the choices stay.
!macro NSIS_HOOK_PREUNINSTALL
  ${If} $UpdateMode <> 1
  ${AndIf} $EXEDIR != $INSTDIR
  !insertmacro ZF_GONE "Directory\Background"
  !insertmacro ZF_GONE "Directory"
  !insertmacro ZF_GONE "Drive"
  ; Windows + E, if it was handed to Zima Files.
  ReadRegStr $0 HKCU "Software\Classes\CLSID\{52205fd8-5dfb-447d-801a-d0b52f2e83e1}\shell\opennewwindow\command" ""
  ${If} $0 == '"$INSTDIR\zima-files.exe"'
    DeleteRegKey HKCU "Software\Classes\CLSID\{52205fd8-5dfb-447d-801a-d0b52f2e83e1}"
  ${EndIf}
  ${EndIf}
!macroend
