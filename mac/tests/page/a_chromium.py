import os; os.environ['BROWSERS']='chromium'
import os, subprocess, sys
from pathlib import Path
here = Path(__file__).resolve().parent
os.environ['PYTHONPATH'] = str(here)
sys.exit(subprocess.run([sys.executable, '-B', '-u', str(here / 'meter/waveforms.py'), 'speed', '60'], env=os.environ).returncode)
