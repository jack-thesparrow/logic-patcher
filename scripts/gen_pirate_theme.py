#!/usr/bin/env python3
"""Synthesize an original 8-bit pirate jingle loop + intro flourish.

Square-wave lead with dotted-eighth echo, triangle bass, noise hats.
Original composition in D minor (Dm - Dm - Bb - C - Dm - Gm - Dm - A7).
Output: 22050 Hz mono 16-bit WAV files.
"""
import math, random, struct, wave, os

SR = 22050
BPM = 152.0
STEP = 60.0 / BPM / 2.0  # eighth note
random.seed(7)

def freq(midi): return 440.0 * 2.0 ** ((midi - 69) / 12.0)

BARS = [
    [(0,74,2),(2,69,1),(3,65,1),(4,69,2),(6,74,2),(8,77,2),(10,81,2),(12,77,1),(13,74,1),(14,69,2)],
    [(0,74,2),(2,77,1),(3,81,1),(4,79,2),(6,77,2),(8,74,2),(10,72,1),(11,69,1),(12,65,2),(14,69,2)],
    [(0,70,2),(2,74,1),(3,77,1),(4,74,2),(6,70,2),(8,65,2),(10,69,1),(11,70,1),(12,74,2),(14,77,2)],
    [(0,72,2),(2,76,1),(3,79,1),(4,81,2),(6,79,2),(8,76,2),(10,72,1),(11,74,1),(12,72,3),(15,71,1)],
    [(0,74,2),(2,69,1),(3,65,1),(4,69,2),(6,74,2),(8,77,2),(10,81,2),(12,79,1),(13,77,1),(14,74,2)],
    [(0,79,2),(2,74,1),(3,70,1),(4,74,2),(6,79,2),(8,82,2),(10,79,1),(11,74,1),(12,70,2),(14,74,2)],
    [(0,74,2),(2,77,1),(3,81,1),(4,77,2),(6,74,2),(8,69,2),(10,65,1),(11,69,1),(12,74,3),(15,72,1)],
    [(0,73,2),(2,69,1),(3,64,1),(4,69,2),(6,73,2),(8,76,2),(10,81,2),(12,80,1),(13,76,1),(14,73,2)],
]
ROOTS = [38, 38, 46, 48, 38, 43, 38, 45]  # D2 D2 Bb2 C3 D2 G2 D2 A2
BASS_PATTERN = {0:0, 2:0, 4:0, 6:12, 8:0, 10:7, 12:0, 14:12}

def square(f, t):
    return 1.0 if math.sin(2*math.pi*f*t) >= 0 else -1.0

def render_lead():
    total = int(STEP * 16 * 8 * SR)
    buf = [0.0]*total
    for bar, events in enumerate(BARS):
        for (step, midi, length) in events:
            start = int((bar*16+step)*STEP*SR)
            dur = int(length*STEP*0.92*SR)
            f = freq(midi)
            for i in range(dur):
                t = i/SR
                env = min(1.0, t/0.008) * (0.75 + 0.25*math.exp(-t*2.5))
                rel = dur - i
                if rel < SR*0.03: env *= rel/(SR*0.03)
                buf[start+i] += 0.30 * env * math.tanh(2.0*square(f, t))
    return buf

def render_bass_hat():
    total = int(STEP * 16 * 8 * SR)
    buf = [0.0]*total
    for bar in range(8):
        root = ROOTS[bar]
        for step, off in BASS_PATTERN.items():
            start = int((bar*16+step)*STEP*SR)
            dur = int(STEP*1.8*SR)
            f = freq(root+off)
            for i in range(dur):
                if start+i >= total: break
                t = i/SR
                env = min(1.0, t/0.006) * math.exp(-t*4.0)
                v = math.sin(2*math.pi*f*t) + 0.3*math.sin(2*math.pi*f*3*t)
                buf[start+i] += 0.34 * env * v
        for step in (2,6,10,14):
            start = int((bar*16+step)*STEP*SR)
            dur = int(0.035*SR)
            for i in range(dur):
                buf[start+i] += 0.05 * (1-i/dur) * (random.random()*2-1)
    return buf

def mix(*bufs_and_gains):
    n = max(len(b) for b,_ in bufs_and_gains)
    out = [0.0]*n
    for buf,g in bufs_and_gains:
        for i,v in enumerate(buf): out[i] += v*g
    return out

def delayed(buf, delay_steps, gain):
    d = int(delay_steps*STEP*SR)
    out = [0.0]*(len(buf)+d)
    for i,v in enumerate(buf): out[i+d] += v*gain
    return out

def write_wav(path, buf):
    peak = max(1e-9, max(abs(v) for v in buf))
    scale = 0.82/peak
    frames = b"".join(struct.pack("<h", int(max(-32767,min(32767, math.tanh(v)*scale*32767)))) for v in buf)
    with wave.open(path, "wb") as w:
        w.setnchannels(1); w.setsampwidth(2); w.setframerate(SR)
        w.writeframes(frames)
    print(path, len(buf)/SR, "s")

lead = render_lead()
loop = mix((lead,1.0), (delayed(lead,3,0.20),1.0), (delayed(lead,6,0.10),1.0), (render_bass_hat(),1.0))
# Loop tail: fade last 80ms very slightly to avoid click, keep musical end clean
tail = int(0.08*SR)
for i in range(tail):
    g = 1.0 - 0.35*(i/tail)
    loop[len(loop)-tail+i] *= g

# Intro flourish: rising arpeggio + chord stab
intro = [0.0]*int(1.4*SR)
arp = [50,53,57,62,65,69,74,86]  # D3 F3 A3 D4 F4 A4 D5 D6
for k, m in enumerate(arp):
    start = int(k*0.11*SR); dur = int(0.16*SR); f = freq(m)
    for i in range(dur):
        t=i/SR; env = min(1.0,t/0.006)*math.exp(-t*5.0)
        intro[start+i] += 0.26*env*math.tanh(2.0*square(f,t))
start = int(0.88*SR)
for m in (62,65,69,74):
    f = freq(m); dur = int(0.5*SR)
    for i in range(dur):
        t=i/SR; env = min(1.0,t/0.006)*math.exp(-t*3.0)
        intro[start+i] += 0.13*env*math.tanh(2.0*square(f,t))
for i in range(int(0.35*SR)):  # noise sweep up
    intro[int(0.55*SR)+i] += 0.05*(i/(0.35*SR))*(random.random()*2-1)

os.makedirs("crates/logic-patcher-gui/assets", exist_ok=True)
write_wav("crates/logic-patcher-gui/assets/pirate-theme.wav", loop)
write_wav("crates/logic-patcher-gui/assets/pirate-intro.wav", intro)
