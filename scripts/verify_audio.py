import subprocess, struct, sys, math
ff, path = sys.argv[1], sys.argv[2]
d = subprocess.run([ff, "-v", "error", "-i", path, "-map", f"0:a:{sys.argv[3] if len(sys.argv)>3 else 0}", "-ac", "1", "-ar", "48000", "-f", "f32le", "-"], capture_output=True).stdout
s = struct.unpack(f"<{len(d)//4}f", d); w = 96
e = [max(abs(x) for x in s[i:i+w]) for i in range(0, len(s)-w, w)]; med = sorted(e)[len(e)//2]
out, i = [], 100
while i < len(e)-100:
    if e[i] < med*0.15:
        j = i
        while j < len(e) and e[j] < med*0.15: j += 1
        out.append((round(i*w/48000, 3), (j-i)*2)); i = j
    else: i += 1
dd = [abs(s[i+1]-2*s[i]+s[i-1]) for i in range(4800, len(s)-4800)]; m2 = sorted(dd)[len(dd)//2]
clicks = sum(1 for i in range(1, len(dd)) if dd[i] > m2*12 and dd[i-1] <= m2*12)
print(f"{len(s)/48000:.1f} s, level {20*math.log10(max(med,1e-9)):.1f} dB, {len(out)} holes {out[:8]}, {clicks} clicks")
