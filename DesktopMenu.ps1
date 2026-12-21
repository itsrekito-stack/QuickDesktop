param([switch]$Remove,[string]$Exe="$PSScriptRoot\QuickDesktop.exe")
$ErrorActionPreference='Stop'
$key='HKCU:\Software\Classes\DesktopBackground\Shell\QuickDesktop.CreateGroup'
if($Remove){
 if(Test-Path -LiteralPath $key){Remove-Item -LiteralPath $key -Recurse}
 return
}
$path=(Resolve-Path -LiteralPath $Exe).Path
New-Item -Path "$key\command" -Force|Out-Null
Set-Item -LiteralPath $key -Value "Создать группу QuickDesktop"
New-ItemProperty -LiteralPath $key -Name Icon -Value ('"'+$path+'",0') -PropertyType String -Force|Out-Null
Set-Item -LiteralPath "$key\command" -Value ('"'+$path+'" --create-group')
