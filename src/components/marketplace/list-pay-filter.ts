'use client'

import { createContext, useContext } from 'react'

/**
 * The "Shows pay" chip and the list it filters (hub question 80): the chip sits in the page's city row, which SellerListings
 * renders as a ready-made node, so the two meet here. Null outside such a list: the chip is not drawn.
 */
export type ListPayFilter = { on: boolean; set: (on: boolean) => void }
export const ListPayFilterContext = createContext<ListPayFilter | null>(null)
export const useListPayFilter = () => useContext(ListPayFilterContext)
