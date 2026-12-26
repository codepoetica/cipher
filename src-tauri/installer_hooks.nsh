!include "StrFunc.nsh"
${StrRep}

!macro NSIS_HOOK_POSTINSTALL
  ; 注册 Chrome Native Messaging Host（仅 Chrome）。
  ; 单引号包裹字符串：内部 " 无需转义，$2 变量仍会展开。
  ; path 用正斜杠（${StrRep} 把反斜杠换掉），避免 JSON 需要转义反斜杠。
  StrCpy $0 "$INSTDIR"
  ${StrRep} $1 $0 "\" "/"
  StrCpy $2 "$1/nm-host.exe"
  FileOpen $3 "$INSTDIR\nm-host.json" w
  FileWrite $3 '{"name":"com.cipher.nmhost","description":"Cipher Native Messaging Host","path":"$2","type":"stdio","allowed_origins":["chrome-extension://inpllfljcinmpamljabkcijndjjbglac/","chrome-extension://cfipgiadppdgbocbhhklaohphkdkgpka/"]}'
  FileClose $3
  WriteRegStr HKCU "Software\Google\Chrome\NativeMessagingHosts\com.cipher.nmhost" "" "$INSTDIR\nm-host.json"
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  DeleteRegKey HKCU "Software\Google\Chrome\NativeMessagingHosts\com.cipher.nmhost"
  Delete "$INSTDIR\nm-host.json"
!macroend
