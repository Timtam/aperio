-- 0077: read the groups of every address book at a provider again.
--
-- A group now has every member its provider names, also one without an address
-- (`GroupMember.reference`). The cached copies have only those with one, and a
-- save of such a copy would tell the provider to take the others out. A delta
-- sync does not send an unchanged group again, so the sync state goes as well.
-- People stay, so that the books are not empty until they are read.
DELETE FROM cache_contacts
 WHERE CASE WHEN json_valid(payload)
            THEN json_type(payload, '$.members') = 'array'
            ELSE 1 END;
DELETE FROM cache_sync_state WHERE scope = 'contacts';
