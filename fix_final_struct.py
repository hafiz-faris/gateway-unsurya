
with open('src/main.rs', 'r') as f:
    lines = f.readlines()

# Hapus TelegramUser di main.rs (baris 71 sampai akhir struct)
# Berdasarkan grep, TelegramUser ada di baris 71.
# Kita hapus blok tersebut.
new_lines = []
i = 0
while i < len(lines):
    if 'struct TelegramUser' in lines[i]:
        # skip sampai '}'
        while i < len(lines) and '}' not in lines[i]:
            i += 1
        i += 1
        continue
    new_lines.append(lines[i])
    i += 1

with open('src/main.rs', 'w') as f:
    f.writelines(new_lines)
