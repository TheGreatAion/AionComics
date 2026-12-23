; Windows File Explorer thumbnail provider registration for .cbz, .cbr, and .cb7.
!define AION_THUMB_CLSID "{7A4C9E2B-5F81-4D63-A914-C2E8B6F103D5}"
!define AION_THUMB_IID "{E357FCCD-A995-4576-B01F-234630154E96}"

!macro NSIS_HOOK_PREINSTALL
  ; If dllhost.exe currently holds aion_thumb.dll open during an upgrade, move it aside so the
  ; new copy can be written without a sharing violation.
  Delete "$INSTDIR\aion_thumb.dll.old"
  Rename "$INSTDIR\aion_thumb.dll" "$INSTDIR\aion_thumb.dll.old"
  Delete /REBOOTOK "$INSTDIR\aion_thumb.dll.old"
  ; The same for the panel helper, in case it is still finishing a page.
  Delete "$INSTDIR\aion-panels.exe.old"
  Rename "$INSTDIR\aion-panels.exe" "$INSTDIR\aion-panels.exe.old"
  Delete /REBOOTOK "$INSTDIR\aion-panels.exe.old"
  ClearErrors
!macroend

!macro NSIS_HOOK_POSTINSTALL
  WriteRegStr SHCTX "Software\Classes\CLSID\${AION_THUMB_CLSID}" "" "AionComics Thumbnail Provider"
  WriteRegStr SHCTX "Software\Classes\CLSID\${AION_THUMB_CLSID}\InprocServer32" "" "$INSTDIR\aion_thumb.dll"
  WriteRegStr SHCTX "Software\Classes\CLSID\${AION_THUMB_CLSID}\InprocServer32" "ThreadingModel" "Both"
  WriteRegStr SHCTX "Software\Classes\.cbz\ShellEx\${AION_THUMB_IID}" "" "${AION_THUMB_CLSID}"
  WriteRegStr SHCTX "Software\Classes\.cbr\ShellEx\${AION_THUMB_IID}" "" "${AION_THUMB_CLSID}"
  WriteRegStr SHCTX "Software\Classes\.cb7\ShellEx\${AION_THUMB_IID}" "" "${AION_THUMB_CLSID}"
  System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, i 0, i 0)'
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  ReadRegStr $0 SHCTX "Software\Classes\.cbz\ShellEx\${AION_THUMB_IID}" ""
  ${If} $0 == "${AION_THUMB_CLSID}"
    DeleteRegKey SHCTX "Software\Classes\.cbz\ShellEx\${AION_THUMB_IID}"
  ${EndIf}
  ReadRegStr $0 SHCTX "Software\Classes\.cbr\ShellEx\${AION_THUMB_IID}" ""
  ${If} $0 == "${AION_THUMB_CLSID}"
    DeleteRegKey SHCTX "Software\Classes\.cbr\ShellEx\${AION_THUMB_IID}"
  ${EndIf}
  ReadRegStr $0 SHCTX "Software\Classes\.cb7\ShellEx\${AION_THUMB_IID}" ""
  ${If} $0 == "${AION_THUMB_CLSID}"
    DeleteRegKey SHCTX "Software\Classes\.cb7\ShellEx\${AION_THUMB_IID}"
  ${EndIf}
  DeleteRegKey SHCTX "Software\Classes\CLSID\${AION_THUMB_CLSID}"
  ; Move aside if dllhost.exe still holds the DLL mapped during uninstall.
  Delete "$INSTDIR\aion_thumb.dll.old"
  Rename "$INSTDIR\aion_thumb.dll" "$INSTDIR\aion_thumb.dll.old"
  Delete /REBOOTOK "$INSTDIR\aion_thumb.dll.old"
  ClearErrors
  System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, i 0, i 0)'
!macroend
