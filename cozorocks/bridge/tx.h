// Copyright 2022, The Cozo Project Authors.
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

#ifndef COZOROCKS_TX_H
#define COZOROCKS_TX_H

#include "common.h"
#include "slice.h"
#include "status.h"
#include "iter.h"

struct TxBridge {
    OptimisticTransactionDB *odb;
    TransactionDB *tdb;
    unique_ptr<Transaction> tx;
    WriteOptions w_opts;
    ReadOptions r_opts;
    OptimisticTransactionOptions o_tx_opts;
    TransactionOptions p_tx_opts;
    ColumnFamilyHandle * cf_handle;

    explicit TxBridge(TransactionDB *tdb_, ColumnFamilyHandle * cf_handle_) :
            odb(nullptr),
            tdb(tdb_),
            tx(),
            w_opts(),
            r_opts(),
            o_tx_opts(),
            p_tx_opts(),
            cf_handle(cf_handle_) {
        // Cozo does not issue DeleteRange through transactions, and the
        // public range_del API writes a tombstone directly. Consider range
        // tombstones so reads cannot observe keys that were deleted with it.
        r_opts.ignore_range_deletions = false;
    }

    inline WriteOptions &get_w_opts() {
        return w_opts;
    }

//    inline ReadOptions &get_r_opts() {
//        return r_opts;
//    }

    inline void verify_checksums(bool val) {
        r_opts.verify_checksums = val;
    }

    inline void fill_cache(bool val) {
        r_opts.fill_cache = val;
    }

    inline unique_ptr<IterBridge> iterator() const {
        return make_unique<IterBridge>(&*tx);
    };

    inline void set_snapshot(bool val) {
        if (tx != nullptr) {
            if (val) {
                tx->SetSnapshot();
            }
        } else {
            o_tx_opts.set_snapshot = val;
            p_tx_opts.set_snapshot = val;
        }
    }

    inline void clear_snapshot() {
        if (tx != nullptr) {
            tx->ClearSnapshot();
        }
    }

    [[nodiscard]] inline DB *get_db() const {
        if (tdb != nullptr) {
            return tdb;
        } else {
            return odb;
        }
    }

    void start();

    inline unique_ptr<PinnableSlice> get(RustBytes key, bool for_update, RocksDbStatus &status) const {
        Slice key_ = convert_slice(key);
        auto ret = make_unique<PinnableSlice>();
        if (for_update) {
            auto s = tx->GetForUpdate(r_opts, cf_handle, key_, &*ret);
            write_status(s, status);
        } else {
            auto s = tx->Get(r_opts, cf_handle, key_, &*ret);
            write_status(s, status);
        }
        return ret;
    }

    inline void exists(RustBytes key, bool for_update, RocksDbStatus &status) const {
        Slice key_ = convert_slice(key);
        auto ret = PinnableSlice();
        if (for_update) {
            auto s = tx->GetForUpdate(r_opts, cf_handle, key_, &ret);
            write_status(s, status);
        } else {
            auto s = tx->Get(r_opts, cf_handle, key_, &ret);
            write_status(s, status);
        }
    }

    inline void put(RustBytes key, RustBytes val, RocksDbStatus &status) const {
        write_status(tx->Put(convert_slice(key), convert_slice(val)), status);
    }

    inline void del(RustBytes key, RocksDbStatus &status) const {
        write_status(tx->Delete(convert_slice(key)), status);
    }

    inline void commit(RocksDbStatus &status) {
        write_status(tx->Commit(), status);
    }

    inline void rollback(RocksDbStatus &status) {
        write_status(tx->Rollback(), status);
    }

    inline void rollback_to_savepoint(RocksDbStatus &status) {
        write_status(tx->RollbackToSavePoint(), status);
    }

    inline void pop_savepoint(RocksDbStatus &status) {
        write_status(tx->PopSavePoint(), status);
    }

    inline void set_savepoint() {
        tx->SetSavePoint();
    }
};

#endif //COZOROCKS_TX_H
