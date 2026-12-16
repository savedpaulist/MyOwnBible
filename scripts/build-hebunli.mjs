// Node.js 24: node scripts/build-hebunli.mjs [MyBibleModules] [output-directory]
// Only the <n> ... <e> pronunciation field of AnaTra+ verses may change.
import { DatabaseSync } from 'node:sqlite';
import { homedir } from 'node:os';
import { join, resolve } from 'node:path';
import { existsSync, mkdirSync, writeFileSync, renameSync, mkdtempSync, rmSync } from 'node:fs';
import assert from 'node:assert/strict';

const src = resolve(process.argv[2] ?? join(homedir(), 'Documents', 'MyBibleModules'));
const dest = resolve(process.argv[3] ?? 'dist');
mkdirSync(dest, {recursive:true});
const target = join(dest,'HebUNLi+.SQLite3');
assert(!existsSync(target), 'Output exists. Choose a new output directory.');
const read = name => new DatabaseSync(join(src, name + '+.SQLite3'), {readOnly:true});
const base = read('AnaTra'), ihbt = read('IHBT');
const field = /<n>[^<]*<e>/gu;
const rows = 'SELECT book_number, chapter, verse, text FROM verses ORDER BY 1,2,3';
const address = v => [v.book_number,v.chapter,v.verse];

// Canonical mark order, remove cantillation, meteg, punctuation and prefix
// separators. Preserve vowel points, dagesh and shin/sin distinctions.
function key(s) {
    return s.normalize('NFD').replace(/[^\u05b0-\u05bc\u05c1\u05c2\u05c7א-ת]/gu,'')
        .replace(/ו([ִֶָ]?)ֹ/gu,'ֹו$1').normalize('NFD');
}
function columns(text) {
    return text.split('</n>').slice(0,-1).map(block => {
        const [raw,strong] = block.split('<S>');
        const form = raw.trim().replace(/<[^>]*>/g,'').trim();
        return {form, strong:strong.split('</S>')[0], key:key(form)};
    });
}
function readings(text) {
    const words = Array.from(text.matchAll(/<e>([^<]+)<\/e> <S>(.*?)<\/S> <n>(.*?)<\/n>/gu),
        ([,form,strong,pron]) => ({form,strong,pron,key:key(form)}));
    assert.equal(words.length, text.match(/<n>/g)?.length ?? 0);
    return words;
}

// Monotone alignment within one chapter. A compound can span multiple IHBT
// words. Never advance both sides merely because their positions coincide.
function align(a,b) {
    const n = a.length, m = b.length;
    const scores = Array.from({length:n+1},() => new Int32Array(m+1));
    const steps = Array.from({length:n},() => new Int8Array(m));
    for (let i = n-1;i>=0;i--) {
        const x = a[i];
        for (let j = m-1;j>=0;j--) {
            const skipA = scores[i+1][j], skipB = scores[i][j+1];
            let best = Math.max(skipA,skipB), step = skipA>skipB ? -1 : 0;
            if (Math.abs(x.verse-b[j].verse)>1) {
                scores[i][j] = best;
                steps[i][j] = step;
                continue;
            }
            let combined = '';
            for (let k = j;k<m && k<j+5;k++) {
                if (b[k].verse!==b[j].verse) break;
                combined+=b[k].key;
                // IHBT prefixes ketiv/qere markers to the next word. AnaTra
                // explicitly marks those boundaries with a double bar.
                const marked = x.form.includes('||') && /^[כק]/u.test(combined);
                if ((combined===x.key || (marked && combined.slice(1)===x.key)) && x.key) {
                    const score = (b[j].verse===x.verse ? 100 : 75) + (b[k].strong===x.strong ? 5 : 0) + scores[i+1][k+1];
                    if (score>best) { best = score; step = k-j+1; }
                    break;
                }
                if (!x.key.startsWith(combined) && !(marked && x.key.startsWith(combined.slice(1)))) break;
            }
            scores[i][j] = best;
            steps[i][j] = step;
        }
    }
    const result = a.map(() => []);
    for (let i = 0,j = 0;i<n && j<m;) {
        const step = steps[i][j];
        if (step<0) i++;
        else if (step===0) j++;
        else { result[i++] = b.slice(j,j+step); j+=step; }
    }
    // Require a contiguous run for any match crossing a verse boundary.
    const supported = result.map((group,i) => {
        if (!group.length || group[0].verse===a[i].verse) return true;
        const before = result[i-1]?.at(-1), after = result[i+1]?.[0];
        return before?.pos===group[0].pos-1 || after?.pos===group.at(-1).pos+1;
    });
    return result.map((group,i) => supported[i]?group:[]);
}

// Reuse a reading only for an identical accented Hebrew form
// whose occurrences in IHBT all have exactly one pronunciation.
const signature = w => w.form.normalize('NFD').replace(/[^\u0591-\u05be\u05c1\u05c2\u05c7א-ת]/gu,'');
const index = new Map();
for (const {text} of ihbt.prepare(rows).iterate()) {
    for (const word of readings(text)) {
        const id = signature(word);
        if (!index.has(id)) index.set(id,word.pron);
        else if (index.get(id)!==word.pron) index.set(id,null);
    }
}

function* chapters() {
    const donor = ihbt.prepare(rows).iterate();
    let chapter = [];
    for (const v of base.prepare(rows).iterate()) {
        const h = donor.next().value;
        assert.deepEqual(address(v),address(h));
        if (chapter.length && (chapter[0].v.book_number!==v.book_number || chapter[0].v.chapter!==v.chapter)) {
            yield chapter;
            chapter = [];
        }
        const locate = w => ({...w,verse:v.verse});
        chapter.push({v,a:columns(v.text).map(locate),b:readings(h.text).map(locate)});
    }
    assert(donor.next().done);
    if (chapter.length) yield chapter;
}

const stats={verses:0,columns:0,adjacentVerse:0,reused:0,matched:0,compounds:0,differentStrong:0,missing:0};
const review = ['book\tchapter\tverse\tcolumn\tAnaTra\tStrong\tIHBT verse\tIHBT form\tIHBT Strong\tpronunciation'];
const report = ['book\tchapter\tverse\tcolumn\tAnaTra\tStrong\tIHBT verse'];
const tmp = mkdtempSync(join(dest,'.hebunli-'));
const file = join(tmp,'HebUNLi+.SQLite3');
let out;
try {
    base.prepare('VACUUM INTO ?').run(file);
    out = new DatabaseSync(file);
    out.exec('BEGIN');
    const update = out.prepare('UPDATE verses SET text=? WHERE book_number=? AND chapter=? AND verse=?');
    for (const chapter of chapters()) {
        const all = chapter.flatMap(row => row.b);
        all.forEach((w,i) => w.pos = i);
        const aligned = align(chapter.flatMap(row => row.a),all);
        let offset = 0;
        for (const {v,a,b} of chapter) {
            const matches = aligned.slice(offset,offset+a.length);
            offset+=a.length;
            stats.verses++;
            let i = 0;
            const text = v.text.replace(field,() => {
                const group = matches[i], word = a[i++];
                stats.columns++;
                if (!group.length && index.get(signature(word))) {
                    stats.reused++;
                    review.push([...address(v),i,word.form,word.strong,'unique form',word.form,'',index.get(signature(word))].join('\t'));
                    return '<n>{'+index.get(signature(word))+'} <e>';
                }
                if (!group.length) {
                    stats.missing++;
                    report.push([...address(v),i,word.form,word.strong,b.map(w => w.form).join(' ')].join('\t'));
                    return '<n><e>';
                }
                if (group[0].verse!==v.verse) stats.adjacentVerse++;
                stats.matched++;
                if (group.length>1) stats.compounds++;
                const different=!group.some(w => w.strong===word.strong);
                if (different) stats.differentStrong++;
                const pron = group.map(w => w.pron).join(' ').replaceAll('– ','–');
                if (different || group.length>1 || group[0].verse!==v.verse) {
                    review.push([...address(v),i,word.form,word.strong,group[0].verse,
                        group.map(w => w.form).join(' '),group.map(w => w.strong).join(' '),pron].join('\t'));
                }
                assert(pron && !/[<>{}]/.test(pron));
                return '<n>{'+pron+'} <e>';
            });
            assert.equal(i,a.length);
            assert.equal(text.replace(field,''),v.text.replace(field,''));
            assert.equal(update.run(text,...address(v)).changes,1);
        }
    }
    assert(stats.columns>0 && stats.matched/stats.columns>0.95);
    const set = out.prepare('UPDATE info SET value=? WHERE name=?');
    const info = (db,name) => db.prepare('SELECT value FROM info WHERE name=?').get(name).value;
    set.run('HebUNLi+ — Танах. Подстрочный перевод AnaTra+, произношение IHBT+', 'description');
    set.run(info(base,'origin')+' / IHBT+: '+info(ihbt,'origin'),'origin');
    set.run('<b>HebUNLi+</b> — иврит, перевод, номера Стронга и морфология из AnaTra+. Произношение из IHBT+. Пропуски означают отсутствие уверенного соответствия.<hr>'+info(base,'detailed_info')+'<hr>'+info(ihbt,'detailed_info'),'detailed_info');
    out.exec('COMMIT');
    assert.equal(out.prepare('PRAGMA integrity_check').get().integrity_check,'ok');
    out.close(); out = null;
    writeFileSync(join(dest,'HebUNLi-review.tsv'),'\ufeff'+review.join('\n'));
    writeFileSync(join(dest,'HebUNLi-missing.tsv'),'\ufeff'+report.join('\n'));
    writeFileSync(join(dest,'HebUNLi-stats.json'),JSON.stringify(stats,null,2)+'\n');
    renameSync(file,target);
    console.log(stats);
} finally {
    out?.close(); base.close(); ihbt.close();
    rmSync(tmp,{recursive:true});
}

