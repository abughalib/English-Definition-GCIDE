# Open English Dictionary (GCIDE)

This project creates an SQLite dictionary definition database from the GNU Collaborative International Dictionary of English (GCIDE). It parses the original GCIDE files via concurrent matching threads and stores the definitions in a structured JSON format within an SQLite database.

### Features
* **Multi-threaded Parsing**: Parses multiple files concurrently using Tokio async runtime.
* **SQLite Pool Connections**: High-performance local insertions through a dedicated SQLite connection pool with Write-Ahead Logging (WAL) enabled.
* **Smart Schema Generation**: Dynamically formats HTML tags and encodes `DictionaryEntry` data models as raw JSON payload strings into database rows.

## Database Schema

```sql
CREATE TABLE dictionary (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    word TEXT NOT NULL UNIQUE,
    data TEXT NOT NULL  -- This will store the JSON representation of the definition
);

CREATE INDEX idx_word ON dictionary(word);
```

### Example Row

* **word:** `hello`
* **data:**

```json
{
  "word": "hello",
  "phonetic": "/həˈloʊ/",
  "meanings": [
    {
      "partOfSpeech": "exclamation",
      "definitions": [
        {
          "definition": "Used as a greeting."
        }
      ]
    }
  ]
}
```

## Setup

1. **Install Rust**  
   If you do not have Rust installed, run the following command to install it:
   ```bash
   curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
   ```

2. **Clone the repository**
   ```bash
   git clone https://github.com/abughalib/English-Definition-GCIDE.git
   cd English-Definition-GCIDE
   ```

3. **Download and extract GCIDE**  
   Download the latest version of GCIDE from the [GNU GCIDE website](https://gcide.gnu.org.ua/download). Extract the downloaded archive and place its contents inside an `assets` directory in the root of the project.
   
   ```bash
   # Create the assets folder
   mkdir -p assets
   
   # After extracting the downloaded gcide archive (e.g., gcide-0.54.tar.gz)
   # move the gcide-0.54 folder into assets/ as gcide
   mv /path/to/extracted/gcide-0.54/ assets/gcide
   ```

## Usage

1. **Run the application**  
   To start the parsing process and populate the SQLite database, run:
   ```bash
   cargo run --release
   ```