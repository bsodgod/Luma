$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
$name = $env:LUMA_NAME; $at = "$env:ProgramData\$name"; $file = "$at\before.json"; $full = "$env:COMPUTERNAME\$name"
$old = Get-LocalUser $name -ErrorAction SilentlyContinue
$was = if (Test-Path $file) { Get-Content $file -Raw | ConvertFrom-Json } else { $null }
if ($old -and (-not $was -or $was.person -ne $env:LUMA_PERSON)) { throw "There is an account called $name already, which is not from your Luma." }
$ts = 'HKLM:\SYSTEM\CurrentControlSet\Control\Terminal Server'
$word = ConvertTo-SecureString $env:LUMA_WORD -AsPlainText -Force
if ($old) { Set-LocalUser $name -Password $word } else {
  if (Test-Path $at) { Remove-Item $at -Recurse -Force }
  New-LocalUser $name -Password $word -PasswordNeverExpires -UserMayNotChangePassword -FullName 'Luma AI' -Description 'For the AI in Luma. Remove it there.' | Out-Null
}
$sid = (Get-LocalUser $name).SID.Value
foreach ($group in 'S-1-5-32-545', 'S-1-5-32-555') { try { Add-LocalGroupMember -SID $group -Member $name } catch { if ($_.FullyQualifiedErrorId -notmatch 'MemberExists') { throw } } }
New-Item $at -ItemType Directory -Force | Out-Null
& "$env:SystemRoot\System32\icacls.exe" $at /inheritance:r /grant:r '*S-1-5-18:(OI)(CI)F' '*S-1-5-32-544:(OI)(CI)F' "*$($env:LUMA_PERSON):(OI)(CI)M" "*${sid}:(OI)(CI)RX" | Out-Null
New-Item "$at\Shared" -ItemType Directory -Force | Out-Null
& "$env:SystemRoot\System32\icacls.exe" "$at\Shared" /grant "*${sid}:(OI)(CI)M" | Out-Null
if (-not $was) { @{ person = $env:LUMA_PERSON; child = $env:LUMA_CHILD; deny = (Get-ItemProperty $ts).fDenyTSConnections } | ConvertTo-Json | Set-Content $file -Encoding ascii }
Copy-Item $env:LUMA_EXE "$at\Luma.exe" -Force
$list = 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Winlogon\SpecialAccounts\UserList'
if (-not (Test-Path $list)) { New-Item $list -Force | Out-Null }
New-ItemProperty $list -Name $name -Value 0 -PropertyType DWord -Force | Out-Null
$does = New-ScheduledTaskAction -Execute "$at\Luma.exe" -Argument '--ai-account host'
$when = New-ScheduledTaskTrigger -AtLogOn -User $full
$who = New-ScheduledTaskPrincipal -UserId $full -LogonType Interactive -RunLevel Limited
$how = New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -ExecutionTimeLimit ([TimeSpan]::Zero) -Priority 4
Register-ScheduledTask 'Luma AI account' -Action $does -Trigger $when -Principal $who -Settings $how -Force | Out-Null
if ((Get-ItemProperty $ts).fDenyTSConnections -ne 0) {
  Set-ItemProperty $ts fDenyTSConnections 0
  Start-Service TermService
  foreach ($i in 1..20) { if (Get-NetTCPConnection -State Listen -OwningProcess (Get-CimInstance Win32_Service -Filter "Name='TermService'").ProcessId -ErrorAction SilentlyContinue) { break }; Start-Sleep -Milliseconds 500; if ($i -eq 12) { Restart-Service TermService -Force } }
}
# Its own settings, so that the first thing it sees is not a page of Windows with questions for a person. They are there while a program of it runs.
$start = New-Object Diagnostics.ProcessStartInfo "$env:SystemRoot\System32\ping.exe", '-n 60 127.0.0.1'
$start.UseShellExecute = $false; $start.CreateNoWindow = $true; $start.LoadUserProfile = $true; $start.WorkingDirectory = $env:SystemRoot
$start.UserName = $name; $start.Domain = $env:COMPUTERNAME; $start.Password = $word
$runs = [Diagnostics.Process]::Start($start)
try {
  foreach ($i in 1..100) { if (Test-Path "Registry::HKEY_USERS\$sid\Software") { break }; Start-Sleep -Milliseconds 200 }
  foreach ($one in @(
    'Policies\Microsoft\Windows\OOBE|DisablePrivacyExperience|1', 'Policies\Microsoft\Windows\CloudContent|DisableWindowsSpotlightFeatures|1', 'Policies\Microsoft\Windows\CloudContent|DisableTailoredExperiencesWithDiagnosticData|1',
    'Policies\Microsoft\Edge|HideFirstRunExperience|1', 'Microsoft\Windows\CurrentVersion\UserProfileEngagement|ScoobeSystemSettingEnabled|0', 'Microsoft\Windows\CurrentVersion\AdvertisingInfo|Enabled|0',
    'Microsoft\Windows\CurrentVersion\ContentDeliveryManager|SilentInstalledAppsEnabled|0', 'Microsoft\Windows\CurrentVersion\ContentDeliveryManager|SubscribedContent-310093Enabled|0', 'Microsoft\Windows\CurrentVersion\ContentDeliveryManager|SubscribedContent-338389Enabled|0')) {
    $key, $value, $to = $one -split '\|'
    $key = "Registry::HKEY_USERS\$sid\Software\$key"
    if (-not (Test-Path $key)) { New-Item $key -Force | Out-Null }
    New-ItemProperty $key -Name $value -Value ([int]$to) -PropertyType DWord -Force | Out-Null
  }
} finally { $runs.Kill() }
