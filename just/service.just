# Pilot background daemons & hardware status recipes.

set working-directory := '..'

[private]
default:
    @just --list service

# Check BLE remote connection, uinput permissions, and daemons
status:
    ./bin/pilot-ctl status

# Start Pilot and background daemons
start:
    ./bin/pilot-ctl start

# Stop Pilot and background daemons
stop:
    ./bin/pilot-ctl stop

# Restart Pilot and background daemons
restart:
    ./bin/pilot-ctl restart

# Follow live systemd logs for Pilot daemons
logs:
    ./bin/pilot-ctl logs
