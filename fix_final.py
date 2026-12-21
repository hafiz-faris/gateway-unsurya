
import re

with open('src/main.rs', 'r') as f:
    lines = f.readlines()

new_lines = []
i = 0
seen_derive = set()
while i < len(lines):
    # Hapus baris derive ganda
    if '#[derive(' in lines[i]:
        if lines[i] in seen_derive:
            i += 1
            continue
        seen_derive.add(lines[i])
    
    new_lines.append(lines[i])
    i += 1

# Tambahkan import yang tertinggal
import_str = 'use crate::modules::telegram::service::{run_stream_worker, run_telegram_poller};
'
new_lines.insert(8, import_str)

with open('src/main.rs', 'w') as f:
    f.writelines(new_lines)
