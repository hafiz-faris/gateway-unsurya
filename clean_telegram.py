
import re

def remove_blocks(file_path, target_names):
    with open(file_path, 'r') as f:
        lines = f.readlines()
    
    new_lines = []
    i = 0
    while i < len(lines):
        # Cari derive atau struct/fn
        is_target = False
        match = re.search(r'(?:pub )?(?:struct|enum|async fn|fn)\s+(\w+)', lines[i])
        if match and match.group(1) in target_names:
            is_target = True
        
        # Cek apakah baris sebelumnya adalah derive
        if i > 0 and '#[derive(' in lines[i-1] and is_target:
            new_lines.pop() # Hapus derive sebelumnya
            
        if is_target:
            # Hapus blok sampai brace count 0
            brace_count = 0
            started = False
            while i < len(lines):
                brace_count += lines[i].count('{')
                brace_count -= lines[i].count('}')
                if brace_count > 0: started = True
                i += 1
                if started and brace_count == 0: break
            continue
        
        new_lines.append(lines[i])
        i += 1
    
    with open(file_path, 'w') as f:
        f.writelines(new_lines)

# Target tambahan untuk Telegram
targets = [
    'TelegramGetUpdatesResponse', 'TelegramUpdate', 'TelegramMessage', 'TelegramChat', 
    'run_telegram_poller', 'run_stream_worker'
]
remove_blocks('src/main.rs', targets)
