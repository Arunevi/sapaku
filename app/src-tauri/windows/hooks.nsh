; Izinkan Sapaku melewati Windows Firewall di semua jenis jaringan (Private, Public, Domain).
; Tanpa ini, jaringan kantor/kafe yang ditandai "Public" memblokir penemuan otomatis dan chat.
!macro NSIS_HOOK_POSTINSTALL
  nsExec::Exec 'netsh advfirewall firewall delete rule name="Sapaku"'
  nsExec::Exec 'netsh advfirewall firewall add rule name="Sapaku" dir=in action=allow program="$INSTDIR\${MAINBINARYNAME}.exe" enable=yes profile=any'
  nsExec::Exec 'netsh advfirewall firewall add rule name="Sapaku" dir=in action=allow protocol=UDP localport=47700 enable=yes profile=any'
  nsExec::Exec 'netsh advfirewall firewall add rule name="Sapaku" dir=in action=allow protocol=TCP localport=47701 enable=yes profile=any'
  nsExec::Exec 'netsh advfirewall firewall add rule name="Sapaku" dir=in action=allow protocol=TCP localport=47710 enable=yes profile=any'
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  nsExec::Exec 'netsh advfirewall firewall delete rule name="Sapaku"'
!macroend
