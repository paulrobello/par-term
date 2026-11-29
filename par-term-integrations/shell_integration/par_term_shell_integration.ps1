# par-term Shell Integration for PowerShell
#
# This script provides shell integration markers for par-term terminal.
# Based on OSC 133 standard (also used by iTerm2, VSCode, etc.)
#
# Features:
# - Prompt navigation (jump between commands)
# - Command status tracking (exit codes)
# - Working directory tracking (OSC 7)
# - User variables (OSC 1337 SetUserVar)
#
# Works on Windows PowerShell 5.1 and PowerShell 7+ (pwsh), on Windows and
# cross-platform pwsh. Install it with par-term's installer (Settings UI or
# `par-term install-shell-integration --shell powershell`); the installer
# wires it into your PowerShell profile with marker comments it can remove
# again on uninstall.

# Only install once per session.
if ($null -eq $global:PAR_TERM_SHELL_INTEGRATION_INSTALLED) {
    $global:PAR_TERM_SHELL_INTEGRATION_INSTALLED = $true

    # Send a user-defined variable (OSC 1337 SetUserVar, base64 value).
    # Users can define par_term_print_user_vars to call this from their own
    # code; par-term's prompt wrapper calls it before rendering the prompt.
    function global:par_term_set_user_var {
        param([string]$Key, [string]$Value)
        if ($null -eq $Value) { $Value = '' }
        $b64 = [Convert]::ToBase64String([Text.Encoding]::UTF8.GetBytes($Value))
        [Console]::Out.Write("$([char]27)]1337;SetUserVar=$Key=$b64$([char]7)")
    }

    # OSC 133;C — command execution start. Payload must stay on one line,
    # so CR/LF/BEL are replaced with spaces.
    function global:par_term_emit_c {
        param([string]$Cmd)
        if ($null -eq $Cmd) { $Cmd = '' }
        $Cmd = $Cmd -replace "`r|`n", ' '
        $Cmd = $Cmd -replace ([char]7).ToString(), ' '
        [Console]::Out.Write("$([char]27)]133;C;$Cmd$([char]7)")
    }

    # OSC 7 — current directory, Windows Terminal drive form ("/C:/Users/x")
    # percent-encoded. par-term percent-decodes the path and treats a
    # hostname of "localhost" (or empty) as local.
    function global:par_term_write_state_data {
        $raw = $executionContext.SessionState.Path.CurrentLocation.ProviderPath
        $raw = $raw -replace '\\', '/'
        if (-not $raw.StartsWith('/')) { $raw = '/' + $raw }
        $hostname = [System.Net.Dns]::GetHostName()
        [Console]::Out.Write("$([char]27)]7;file://$hostname$([uri]::EscapeDataString($raw))$([char]7)")
        if (Get-Command par_term_print_user_vars -ErrorAction SilentlyContinue) {
            & par_term_print_user_vars
        }
    }

    # Users can define their own par_term_print_user_vars before sourcing;
    # only provide the no-op when none exists.
    if (-not (Get-Command par_term_print_user_vars -ErrorAction SilentlyContinue)) {
        function global:par_term_print_user_vars { }
    }

    # Capture the user's prompt before replacing it.
    $global:PAR_TERM_ORIGINAL_PROMPT = (Get-Command prompt).ScriptBlock

    # OSC 133;D (exit code) and ;A (prompt start) precede the user's prompt,
    # ;B (prompt end) follows it, all returned inside the prompt string.
    # $? true means success; a stale $LASTEXITCODE from an earlier native
    # command must not turn a successful cmdlet into a failure, so it is
    # trusted only when $? was false.
    function global:prompt {
        $exit = if ($?) { 0 } elseif ($LASTEXITCODE) { $LASTEXITCODE } else { 1 }
        $out = "$([char]27)]133;D;$exit$([char]7)"
        $out += "$([char]27)]133;A$([char]7)"
        par_term_write_state_data
        $out += "$(& $global:PAR_TERM_ORIGINAL_PROMPT)"
        $out += "$([char]27)]133;B$([char]7)"
        return $out
    }

    # OSC 133;C analog: wrap PSReadLine's ReadLine so pressing Enter emits
    # the command-start marker just before execution. Skipped when PSReadLine
    # is not available, in which case C markers are simply never emitted.
    if (Get-Module -ListAvailable PSReadLine) {
        function global:PSConsoleHostReadLine {
            try {
                $line = [Microsoft.PowerShell.PSConsoleReadLine]::ReadLine($Host.Runspace, $Host)
                if ($line) {
                    par_term_emit_c $line
                }
                $line
            } catch {
                $Host.UI.ReadLine()
            }
        }
    }

    # Send initial state
    par_term_write_state_data

    # Identify shell integration version
    [Console]::Out.Write("$([char]27)]1337;ShellIntegrationVersion=1;shell=powershell$([char]7)")
}
