# Puts a dummy Comic Vine key in a test database (the test refuses every Comic Vine call).
import sqlite3
import sys

c = sqlite3.connect(sys.argv[1])
c.execute("insert or replace into settings(key, value) values('cv_api_key', 'dummy-key-for-tests')")
c.commit()
print("dummy key set")
