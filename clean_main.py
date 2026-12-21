
import sys

with open('src/main.rs', 'r') as f:
    lines = f.readlines()

# Hapus 1301-1353 (hapus yang lebih besar dulu agar index tetap valid)
del lines[1300:1353]
# Hapus 57-85
del lines[56:85]

# Tambahkan import setelah mod config; mod shared; mod modules;
# Cari baris yang tepat untuk insert
for i, line in enumerate(lines):
    if 'mod modules;' in line:
        lines.insert(i + 1, 'use crate::modules::ai_gateway::{model::*, service::*};
')
        break

with open('src/main.rs', 'w') as f:
    f.writelines(lines)
