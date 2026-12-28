$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
$name = $env:LUMA_NAME; $at = "$env:ProgramData\$name"; $file = "$at\before.json"
if (-not (Test-Path $file)) { throw 'This is not from Luma, so it stays.' }
$was = Get-Content $file -Raw | ConvertFrom-Json
Unregister-ScheduledTask 'Luma AI account' -Confirm:$false -ErrorAction SilentlyContinue
$user = Get-LocalUser $name -ErrorAction SilentlyContinue
if ($user) {
  $sid = $user.SID.Value
  # Its files first: without the account nobody would know whose they are, if this has to be done again.
  foreach ($i in 1..10) { $profile = Get-CimInstance Win32_UserProfile -Filter "SID='$sid'"; if (-not $profile) { break }; try { $profile | Remove-CimInstance } catch { if ($i -eq 10) { throw }; Start-Sleep 1 } }
  Remove-LocalUser -SID $sid
}
Remove-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Winlogon\SpecialAccounts\UserList' $name -ErrorAction SilentlyContinue
if ($was.deny -eq 1) { Set-ItemProperty 'HKLM:\SYSTEM\CurrentControlSet\Control\Terminal Server' fDenyTSConnections 1 }
# Its program may still be ending. The note on how Windows was goes last, so that this can be done again.
foreach ($i in 1..30) { try { Get-ChildItem $at -Force | Where-Object FullName -ne $file | Remove-Item -Recurse -Force; break } catch { if ($i -eq 30) { throw }; Start-Sleep -Milliseconds 500 } }
Remove-Item $at -Recurse -Force
