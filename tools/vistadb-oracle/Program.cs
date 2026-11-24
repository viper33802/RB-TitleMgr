// Dev-only VistaDB 3.5 test oracle. Never shipped.
// Runs the original VistaDB.NET20.dll (byte-patched by tools/vistadb-patch so it runs off Windows)
// to dump schemas/rows and to generate controlled databases for format diffing.
//
//   schema <file>            print database/table/column/index schema
//   dump   <file> <outdir>   write <outdir>/<Table>.jsonl, one row per line, values in table order
//   exp1   <file>            create a 1-table DB in steps, snapshotting <file>.<step> after each
using System.Text.Json;
using VistaDB;
using VistaDB.DDA;

AppDomain.CurrentDomain.AssemblyResolve += (s, e) =>
    e.Name.StartsWith("System.Management,") ? typeof(System.Management.ManagementObjectSearcher).Assembly : null;
System.Text.Encoding.RegisterProvider(System.Text.CodePagesEncodingProvider.Instance);
var dda = VistaDBEngine.Connections.OpenDDA();
string f = args[1];

switch (args[0])
{
    case "schema":
    {
        using var db = dda.OpenDatabase(f, VistaDBDatabaseOpenMode.NonexclusiveReadOnly, null);
        Console.WriteLine($"PageSize={db.PageSize} Culture={db.Culture?.Name} LCID={db.Culture?.LCID} CaseSensitive={db.CaseSensitive}");
        foreach (string t in db.EnumTables())
        {
            var s = db.TableSchema(t);
            using var tb = db.OpenTable(t, false, true);
            Console.WriteLine($"TABLE {t} rows={tb.RowCount} cols={s.ColumnCount}");
            for (int i = 0; i < s.ColumnCount; i++)
            {
                var c = s[i];
                Console.WriteLine($"  col[{i}] {c.Name} {c.Type} max={c.MaxLength} cp={c.CodePage} null={c.AllowNull} enc={c.Encrypted} packed={c.Packed} fixed={c.FixedType}");
            }
            foreach (IVistaDBIndexInformation ix in s.Indexes.Values)
                Console.WriteLine($"  idx {ix.Name} key={ix.KeyExpression} pk={ix.Primary} uniq={ix.Unique}");
        }
        break;
    }
    case "dump":
    {
        string outDir = args[2];
        Directory.CreateDirectory(outDir);
        using var db = dda.OpenDatabase(f, VistaDBDatabaseOpenMode.NonexclusiveReadOnly, null);
        foreach (string t in db.EnumTables())
        {
            var s = db.TableSchema(t);
            using var tb = db.OpenTable(t, false, true);
            using var w = new StreamWriter(Path.Combine(outDir, t + ".jsonl"));
            long n = 0;
            tb.First();
            while (!tb.EndOfTable)
            {
                var row = new object[s.ColumnCount];
                for (int i = 0; i < s.ColumnCount; i++)
                {
                    var v = tb.Get(i);
                    row[i] = v.IsNull ? null : v.Value is byte[] b ? Convert.ToBase64String(b) : v.Value;
                }
                w.WriteLine(JsonSerializer.Serialize(row));
                n++;
                tb.Next();
            }
            Console.WriteLine($"{t}: {n}");
        }
        break;
    }
    case "exp1":
    {
        void Snap(string tag) { File.Copy(f, $"{f}.{tag}", true); Console.WriteLine($"{tag}: {new FileInfo(f).Length} bytes"); }
        if (File.Exists(f)) File.Delete(f);
        using (var db = dda.CreateDatabase(f, false, null, 1, 1033, true)) { }
        Snap("0empty");
        using (var db = dda.OpenDatabase(f, VistaDBDatabaseOpenMode.ExclusiveReadWrite, null))
        {
            var s = db.NewTable("Genres");
            s.AddColumn("Key", VistaDBType.VarChar, 250, 1252);
            s.DefineColumnAttributes("Key", false, false, false, false, null, null);
            s.AddColumn("Value", VistaDBType.NText);
            s.DefineIndex("IX_Key", "Key", true, true);
            using (var t = db.CreateTable(s, false, false)) { }
        }
        Snap("1table");
        foreach (var (k, v, tag) in new[] { ("AAAA", "{ x = \"hello\" }", "2row1"), ("BBBB", "{ y = \"world\" }", "3row2") })
        {
            using var db = dda.OpenDatabase(f, VistaDBDatabaseOpenMode.ExclusiveReadWrite, null);
            using var t = db.OpenTable("Genres", false, false);
            t.Insert(); t.PutString("Key", k); t.PutString("Value", v); t.Post();
            Snap(tag);
        }
        break;
    }
    case "exp2":
    {
        // Node splits, long (out-of-line) NText, Image/TinyInt/Int columns.
        if (File.Exists(f)) File.Delete(f);
        using (var db = dda.CreateDatabase(f, false, null, 1, 1033, true)) { }
        using (var db = dda.OpenDatabase(f, VistaDBDatabaseOpenMode.ExclusiveReadWrite, null))
        {
            var s = db.NewTable("Genres");
            s.AddColumn("Key", VistaDBType.VarChar, 250, 1252);
            s.DefineColumnAttributes("Key", false, false, false, false, null, null);
            s.AddColumn("Value", VistaDBType.NText);
            s.DefineIndex("IX_Key", "Key", true, true);
            using (var t = db.CreateTable(s, false, false)) { }
            var c = db.NewTable("Cache");
            c.AddColumn("Name", VistaDBType.VarChar, 250, 1252);
            c.DefineColumnAttributes("Name", false, false, false, false, null, null);
            c.AddColumn("Data", VistaDBType.Image);
            c.AddColumn("Type", VistaDBType.TinyInt);
            c.AddColumn("Size", VistaDBType.Int);
            c.DefineIndex("IX_Key", "Name", true, true);
            using (var t = db.CreateTable(c, false, false)) { }
        }
        using (var db = dda.OpenDatabase(f, VistaDBDatabaseOpenMode.ExclusiveReadWrite, null))
        {
            using (var t = db.OpenTable("Genres", false, false))
            {
                // keys inserted out of order so index order != row-id order
                for (int i = 0; i < 300; i++)
                {
                    int k = (i * 7919) % 300;
                    t.Insert(); t.PutString("Key", (1000 + k).ToString());
                    t.PutString("Value", $"{{ genre_id = {1000 + k} , genre_name = \"Name {k} {new string('x', k % 40)}\" }}");
                    t.Post();
                }
                t.Insert(); t.PutString("Key", "LONG1");
                t.PutString("Value", string.Concat(Enumerable.Range(0, 400).Select(i => $"[{i:D4}]"))); // 2400 bytes
                t.Post();
                t.Insert(); t.PutString("Key", "NULLV"); t.Post(); // NULL Value
                t.Insert(); t.PutString("Key", "UTF8"); t.PutString("Value", "café – 日本"); t.Post();
            }
            using (var t = db.OpenTable("Cache", false, false))
            {
                var rnd = new Random(42);
                foreach (var (name, len, type) in new[] { ("small.jpg", 50, (byte)1), ("big.jpg", 5000, (byte)2), ("empty", 0, (byte)3) })
                {
                    var b = new byte[len]; for (int i = 0; i < len; i++) b[i] = (byte)(i % 251);
                    t.Insert(); t.PutString("Name", name); t.Put(1, b); t.Put(2, type); t.Put(3, len); t.Post();
                }
                t.Insert(); t.PutString("Name", "nulls"); t.Post();
            }
        }
        Console.WriteLine($"{new FileInfo(f).Length} bytes");
        break;
    }
    case "ops":
    {
        // Apply a JSON list of operations through the DDA API (same engine path the kiosk/legacy
        // app use). ops file: [{ "op": "insert"|"update"|"delete", "table": "...", "key": "...",
        //   "values": { "Col": "text" | {"base64": "..."} | 123 } }]
        var ops = JsonDocument.Parse(File.ReadAllText(args[2])).RootElement;
        using var db = dda.OpenDatabase(f, VistaDBDatabaseOpenMode.ExclusiveReadWrite, null);
        foreach (var op in ops.EnumerateArray())
        {
            string kind = op.GetProperty("op").GetString(), table = op.GetProperty("table").GetString();
            using var t = db.OpenTable(table, false, false);
            var s = db.TableSchema(table);
            string keyCol = s[0].Name;
            void PutAll()
            {
                if (!op.TryGetProperty("values", out var vals)) return;
                foreach (var p in vals.EnumerateObject())
                {
                    int idx = -1;
                    for (int i = 0; i < s.ColumnCount; i++) if (s[i].Name == p.Name) idx = i;
                    if (p.Value.ValueKind == JsonValueKind.String) t.PutString(p.Name, p.Value.GetString());
                    else if (p.Value.ValueKind == JsonValueKind.Number) t.Put(idx, p.Value.GetInt32());
                    else if (p.Value.ValueKind == JsonValueKind.Object) t.Put(idx, Convert.FromBase64String(p.Value.GetProperty("base64").GetString()));
                }
            }
            bool Seek(string key)
            {
                t.ActiveIndex = s.Indexes.Values.Cast<IVistaDBIndexInformation>().First().Name;
                t.First();
                while (!t.EndOfTable) { if (t.Get(0).Value?.ToString() == key) return true; t.Next(); }
                return false;
            }
            string key = op.GetProperty("key").GetString();
            switch (kind)
            {
                case "insert": t.Insert(); t.PutString(keyCol, key); PutAll(); t.Post(); break;
                case "update": if (!Seek(key)) throw new Exception($"{table} {key} not found"); PutAll(); t.Post(); break;
                case "delete": if (!Seek(key)) throw new Exception($"{table} {key} not found"); t.Delete(); break;
            }
            Console.WriteLine($"{kind} {table} {key} ok");
        }
        break;
    }
    default:
        Console.Error.WriteLine("usage: schema|dump|exp1|exp2|ops <file> [outdir|opsfile]");
        return 2;
}
return 0;
