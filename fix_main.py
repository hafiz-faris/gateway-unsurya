
with open('src/main.rs', 'r') as f:
    lines = f.readlines()

# Hapus baris 254 jika itu adalah karakter ')' yang salah
if lines[253].strip() == ')':
    del lines[253]

with open('src/main.rs', 'w') as f:
    f.writelines(lines)
