; Tauri /UPDATE overlays files. Remove old files through the registered
; previous uninstaller, using /UPDATE to preserve workspace and shortcuts.
; No recursive deletion. Failure after removal may require manual reinstall.
!macro LV24_REJECT_REDIRECT PATH
  System::Call 'kernel32::GetFileAttributesW(w "${PATH}") i.r0'
  ${If} $0 = -1
    SetErrorLevel 1
    Abort "Cannot inspect existing installation path."
  ${EndIf}
  IntOp $1 $0 & 0x400
  ${If} $1 <> 0
    SetErrorLevel 1
    Abort "Refusing to update a redirected installation path."
  ${EndIf}
!macroend

!macro NSIS_HOOK_PREINSTALL
  ${If} $UpdateMode = 1
  ${AndIf} ${FileExists} "$INSTDIR\engine\lv24-seo\*.*"
    ReadRegStr $R0 SHCTX "${MANUPRODUCTKEY}" ""
    ReadRegStr $R1 SHCTX "${UNINSTKEY}" "UninstallString"
    ${If} $R0 != "$INSTDIR"
    ${OrIf} $R1 != '$\"$INSTDIR\uninstall.exe$\"'
    ${OrIfNot} ${FileExists} "$INSTDIR\uninstall.exe"
    ${OrIfNot} ${FileExists} "$INSTDIR\engine\lv24-seo\lv24-seo.exe"
      SetErrorLevel 1
      Abort "Cannot identify previous LV24 installation. Reinstall manually into a clean directory."
    ${EndIf}
    !insertmacro LV24_REJECT_REDIRECT "$INSTDIR"
    !insertmacro LV24_REJECT_REDIRECT "$INSTDIR\engine"
    !insertmacro LV24_REJECT_REDIRECT "$INSTDIR\engine\lv24-seo"
    !insertmacro LV24_REJECT_REDIRECT "$INSTDIR\uninstall.exe"
    !insertmacro CheckIfAppIsRunning "$INSTDIR\${MAINBINARYNAME}.exe" "${PRODUCTNAME}"
    !insertmacro CheckIfAppIsRunning "$INSTDIR\engine\lv24-seo\lv24-seo.exe" "LV24 SEO engine"
    DetailPrint "Removing previous registered engine before update..."
    ClearErrors
    ExecWait '"$INSTDIR\uninstall.exe" /S /UPDATE _?=$INSTDIR' $R2
    ${If} ${Errors}
    ${OrIf} $R2 != 0
    ${OrIf} ${FileExists} "$INSTDIR\engine\lv24-seo\*.*"
    ${OrIf} ${FileExists} "$INSTDIR\${MAINBINARYNAME}.exe"
      SetErrorLevel 1
      Abort "Previous installation cleanup did not complete. Reinstall manually."
    ${EndIf}
    Delete "$INSTDIR\uninstall.exe"
    SetOutPath "$INSTDIR"
  ${EndIf}
!macroend
