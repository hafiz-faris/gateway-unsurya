
with open('src/main.rs', 'r') as f:
    lines = f.readlines()

# Hapus baris 250-255 yang tampaknya adalah sisa fungsi yang tidak lengkap
# Setelah dianalisis, baris 254 adalah akhir dari fungsi yang terpotong.
# Kita akan hapus mulai baris 248 hingga 255.
del lines[248:256]

with open('src/main.rs', 'w') as f:
    f.writelines(lines)
