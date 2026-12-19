#!/bin/sh
while kill -0 1062701 2>/dev/null; do sleep 3; done
python3 bench1.py c; python3 bench1.py d
